//! DanyWhere: why a post-processing failed, for the notice that says so
//! (`NoticeCode::PostProcessFailed`, `FilePostProcessFailed`,
//! `HistoryPostProcessFailed`). Decided by the user on 2026-11-23: the
//! notice names the actual reason, short, so the user knows what to change.
//!
//! Rust sends no text: the notice's detail is a small JSON object
//! ([`PostProcessFailure::notice_detail`]) that `src/lib/postProcessFailure.ts`
//! turns into a translated sentence after the notice's explanation. Its
//! fields: `reason` (below), `providerId` and `provider` (the provider's id
//! and stored label; the frontend translates the custom provider's name),
//! `model`, and per reason `seconds`, `status` or `error`.
//!
//! | `reason`          | when                                                        | own field |
//! |-------------------|-------------------------------------------------------------|-----------|
//! | `not-set-up`      | the setup was never finished and post-processing can't run (`post_process_setup::missing_reason`) | |
//! | `no-provider`     | no provider is selected                                     |           |
//! | `no-model`        | the provider has no model chosen                            |           |
//! | `no-prompt`       | no active prompt has a text                                 |           |
//! | `no-api-key`      | refused (401/403) and no API key is set                     |           |
//! | `no-sign-in`      | ChatGPT's plan without its sign-in (signed out, or never signed in) | |
//! | `key-refused`     | refused (401/403) with the API key set                      |           |
//! | `no-credit`       | the account has no credit left (402, Anthropic's "credit balance is too low", OpenAI's `insufficient_quota`, "insufficient balance") | |
//! | `free-daily-limit`| OpenRouter's free models: the day's requests are used up (`free-models-per-day`, or a 429 on the free tier while the key info says none is left, `openrouter_tier::refine_failure`) | |
//! | `key-limit`       | OpenRouter: the key's own credit limit is used up (`limit_source` `openrouter_key_limit`) | |
//! | `free-busy`       | OpenRouter: the free model is busy at its provider (429 "rate-limited upstream" of a `:free` model, `upstream_provider_shared_pool`) | |
//! | `plan-limit`      | ChatGPT: the plan's usage limit is reached (`subscription_sharing_usage_limit_exceeded`) | |
//! | `plan-not-eligible` | ChatGPT: the plan can't be used by apps (`subscription_sharing_user_not_eligible`, an error starting with `plan-not-eligible:`) | |
//! | `sign-in-expired` | the sign-in is no longer valid (an error starting with `sign-in-expired:`, ChatGPT's `subscription_sharing_invalid_user`) | |
//! | `rate-limited`    | another 429: too many requests or tokens for now (Groq's tokens per minute, OpenAI's and Anthropic's rate limits) | |
//! | `model-not-found` | the provider doesn't have the model (404 naming the model, `model_not_found`, "model … not found / does not exist") | |
//! | `unreachable`     | no connection: refused, unknown host, TLS                   |           |
//! | `timeout`         | no answer within the time limit                             | `seconds` |
//! | `status`          | another HTTP status                                         | `status`  |
//! | `empty-reply`     | the answer had no text                                      |           |
//! | `truncated`       | the answer was cut off at the output limit                  |           |
//! | `implausible-reply` | the answer was no text: a placeholder, the answer format as text, an echo of the frame (`reply_check`) | |
//! | `too-long-for-local-model` | the model on this computer: the request and its answer don't fit into what it holds at once (an answer cut off, or `context_length_exceeded`; [`classify_provider_error`]) | |
//! | `unavailable`     | the provider can't run here (Apple Intelligence)            |           |
//! | `too-little-memory` | the model on this computer: its helper had too little memory to load it or to answer, since another program holds the graphics memory (`memory_shortage`; [`classify_provider_error`]); tried once more before (`danywhere_llm::flow`) | |
//! | `profile-gone`    | History's wand with the profile of the entry's application: that profile was deleted after the menu named it (`entry_app_profile`); nothing was sent | |
//! | `other`           | anything else; also the message of an error answer 5xx of the model on this computer ([`classify_provider_error`]) | `error`, the raw error or that message, shortened |
//!
//! A notice about a post-processing History ran with the profile of the
//! entry's application names that profile: `profile`, its name
//! ([`PostProcessFailure::notice_in_profile`]).
//!
//! A failure whose reason isn't known ([`FailureReason::Unknown`]) has no
//! detail, and the frontend shows what it showed before; so does a detail it
//! can't read (an older or newer one).
//!
//! DanyWhere (the selected text as context, 2026-11-30): a failed rework of
//! the selected text inserts nothing and leaves the selection as it was, so
//! its notice can't say the transcript went in as it is. Its detail carries
//! `"rework": true` besides the reason ([`PostProcessFailure::rework_notice`];
//! `{"rework": true}` alone for a reason not known). That goes with the old
//! way: a dictation no longer reads the selection
//! ([`crate::text_selection::LOOKED_AT_BY_DICTATION`]), so no rework fails,
//! and the frontend reads the mark as nothing more than the reason.

use std::sync::OnceLock;

use regex::Regex;

use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::settings::AppSettings;

/// DanyWhere: how the error of an error answer of `llm_client` begins; its
/// status and body follow ("404 Not Found: {…}"). [`classify_llm_error`]
/// reads them, to name the reason in the notice.
pub const STATUS_ERROR_PREFIX: &str = "API request failed with status ";

/// DanyWhere: how the error of an answer cut off at the output limit begins.
pub const TRUNCATED_ERROR_PREFIX: &str = "Response was truncated";

/// How the error of a failure inside the stream of ChatGPT's plan begins,
/// when its code is none of the documented ones with an HTTP status; the
/// code, ": " and the provider's message follow (`llm_responses`).
pub const STREAM_FAILED_PREFIX: &str = "Response failed: ";

/// How the error of a response of ChatGPT's plan that ended incomplete
/// begins; the provider's reason follows (`llm_responses`).
pub const INCOMPLETE_PREFIX: &str = "Response incomplete: ";

/// Why a post-processing failed. See the module's table for when each one
/// is used.
///
/// Its `Debug` leaves the words of [`FailureReason::Other`] out
/// (`log_without_words`): log lines name a reason with `{reason:?}`, and
/// the raw error may repeat what was dictated.
#[derive(Clone, PartialEq, Eq)]
pub enum FailureReason {
    /// The setup was never finished, and post-processing can't run (review
    /// of 2026-11-27, M7).
    NotSetUp,
    NoProvider,
    NoModel,
    NoPrompt,
    NoApiKey,
    /// ChatGPT's plan without its sign-in (review of 2026-11-27, M2).
    NoSignIn,
    KeyRefused,
    /// The provider's account has no credit left.
    NoCredit,
    /// OpenRouter's free models: the day's requests are used up.
    FreeDailyLimit,
    /// OpenRouter: the key's own credit limit is used up.
    KeyLimit,
    /// OpenRouter: the free model is busy at its provider right now.
    FreeBusy,
    /// ChatGPT: the plan's usage limit is reached.
    PlanLimit,
    /// ChatGPT: the plan can't be used by apps.
    PlanNotEligible,
    /// The sign-in (ChatGPT) is no longer valid.
    SignInExpired,
    /// Too many requests or tokens for now; waiting helps.
    RateLimited,
    ModelNotFound,
    Unreachable,
    /// The time limit from the settings comes with the failure
    /// ([`PostProcessFailure::new`]).
    Timeout,
    Status(u16),
    EmptyReply,
    Truncated,
    /// DanyWhere: the answer was no text (`reply_check`).
    ImplausibleReply,
    /// DanyWhere: the model on this computer can't hold the request and its
    /// answer at once (user, 2026-12-05 16:32, option a of the time limit's
    /// session): its own notice instead of "cut off".
    TooLongForLocalModel,
    Unavailable,
    /// DanyWhere: the local model's file is not on this computer (not yet
    /// downloaded, or deleted in Storage).
    LocalModelMissing,
    /// DanyWhere: the model on this computer had too little memory to load
    /// or to answer: another program (a game, another model) holds the
    /// graphics memory (`memory_shortage`).
    TooLittleMemory,
    /// DanyWhere: a DanyWhere server was to post-process and didn't: no
    /// session with it, a model it doesn't offer, a full queue, a job it
    /// couldn't run (`post_process_place`). Nothing went to another
    /// provider.
    ServerDidNotPostProcess,
    /// DanyWhere: History's wand was to post-process with the profile of
    /// the entry's application (`entry_app_profile`), and that profile was
    /// deleted after the menu named it. Nothing was sent.
    ProfileGone,
    /// The raw error, shortened to [`MAX_ERROR_CHARS`].
    Other(String),
    /// No detail: the notice says what it said before this was built.
    Unknown,
}

impl std::fmt::Debug for FailureReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::NotSetUp => "NotSetUp",
            Self::NoProvider => "NoProvider",
            Self::NoModel => "NoModel",
            Self::NoPrompt => "NoPrompt",
            Self::NoApiKey => "NoApiKey",
            Self::NoSignIn => "NoSignIn",
            Self::KeyRefused => "KeyRefused",
            Self::NoCredit => "NoCredit",
            Self::FreeDailyLimit => "FreeDailyLimit",
            Self::KeyLimit => "KeyLimit",
            Self::FreeBusy => "FreeBusy",
            Self::PlanLimit => "PlanLimit",
            Self::PlanNotEligible => "PlanNotEligible",
            Self::SignInExpired => "SignInExpired",
            Self::RateLimited => "RateLimited",
            Self::ModelNotFound => "ModelNotFound",
            Self::Unreachable => "Unreachable",
            Self::Timeout => "Timeout",
            Self::Status(status) => return write!(formatter, "Status({status})"),
            Self::EmptyReply => "EmptyReply",
            Self::Truncated => "Truncated",
            Self::ImplausibleReply => "ImplausibleReply",
            Self::TooLongForLocalModel => "TooLongForLocalModel",
            Self::Unavailable => "Unavailable",
            Self::LocalModelMissing => "LocalModelMissing",
            Self::TooLittleMemory => "TooLittleMemory",
            Self::ServerDidNotPostProcess => "ServerDidNotPostProcess",
            Self::ProfileGone => "ProfileGone",
            Self::Other(error) => {
                return write!(
                    formatter,
                    "Other({})",
                    crate::log_without_words::error_without_words(error)
                )
            }
            Self::Unknown => "Unknown",
        };
        formatter.write_str(name)
    }
}

/// The longest raw error a notice carries, in characters.
pub const MAX_ERROR_CHARS: usize = 200;

/// How the error of a sign-in that is no longer valid begins (a refresh
/// token the provider refuses, e.g. ChatGPT's `invalid_grant`); the
/// provider's code follows.
pub const SIGN_IN_EXPIRED_PREFIX: &str = "sign-in-expired:";

/// How the error of a sign-in begins whose plan apps may not use (strand
/// C's `ChatGptError::NotEligible`).
pub const PLAN_NOT_ELIGIBLE_PREFIX: &str = "plan-not-eligible:";

/// A failed post-processing: why, and with which provider and model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostProcessFailure {
    pub reason: FailureReason,
    /// The provider's id and stored label.
    pub provider: Option<(String, String)>,
    pub model: Option<String>,
    /// The time limit, for [`FailureReason::Timeout`].
    pub seconds: Option<u64>,
}

/// DanyWhere: how the text pieces of a dictation whose post-processing
/// failed stay ([`PostProcessFailure::notice_with_pieces_kept`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PiecesKept {
    /// What was spoken went in alone; the pieces stay collected for the
    /// next dictation.
    SpokenInserted,
    /// Nothing was spoken, so nothing went in; the pieces stay collected
    /// for the next dictation.
    NothingInserted,
    /// A spoken instruction alone worked on disabled text pieces: nothing
    /// went in, and they stay disabled, so the next dictation doesn't take
    /// them, but the same instruction alone takes them again
    /// (`context_collection::disabled`).
    StayDisabled,
}

impl PiecesKept {
    /// The detail's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Self::SpokenInserted => "spoken_inserted",
            Self::NothingInserted => "nothing_inserted",
            Self::StayDisabled => "stay_disabled",
        }
    }
}

impl PostProcessFailure {
    /// `reason` with the provider and model `settings` post-process with,
    /// and for a timeout the time limit they set. "Not set up" names none:
    /// before the setup the provider is nothing the user chose.
    pub fn new(settings: &AppSettings, reason: FailureReason) -> Self {
        let provider = settings
            .active_post_process_provider()
            .filter(|_| reason != FailureReason::NotSetUp);
        let model = provider
            .and_then(|provider| settings.post_process_models.get(&provider.id))
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty());
        let seconds = (reason == FailureReason::Timeout)
            .then(|| crate::llm_timeouts::post_process_timeout(settings).as_secs());
        Self {
            reason,
            provider: provider.map(|provider| (provider.id.clone(), provider.label.clone())),
            model,
            seconds,
        }
    }

    /// A timeout after `limit`, with the provider and model `settings`
    /// post-process with. DanyWhere: the local model's limit grows with the
    /// dictation (`llm_timeouts::post_process_timeout_for`), so the notice
    /// names the one that ran out.
    pub fn timed_out(settings: &AppSettings, limit: std::time::Duration) -> Self {
        Self {
            seconds: Some(limit.as_secs()),
            ..Self::new(settings, FailureReason::Timeout)
        }
    }

    /// A failure whose reason isn't known: its notice has no detail.
    pub fn unknown() -> Self {
        Self {
            reason: FailureReason::Unknown,
            provider: None,
            model: None,
            seconds: None,
        }
    }

    /// `reason` for a post-processing that a DanyWhere server ran with
    /// `model` (`post_process_place`). A model of the server's own has no
    /// provider, and its id is the model the notice names; one the server
    /// handed on is the profile's provider and model, as [`Self::new`]
    /// names them. A timeout names `limit`, the time the job was given.
    pub fn on_server(
        settings: &AppSettings,
        model: &crate::post_process_job::JobModel,
        reason: FailureReason,
        limit: std::time::Duration,
    ) -> Self {
        let seconds = (reason == FailureReason::Timeout).then_some(limit.as_secs());
        match model {
            crate::post_process_job::JobModel::Own { id } => Self {
                reason,
                provider: None,
                model: Some(id.clone()),
                seconds,
            },
            crate::post_process_job::JobModel::Forwarded { .. } => Self {
                seconds,
                ..Self::new(settings, reason)
            },
        }
    }

    /// A DanyWhere server was to post-process and didn't
    /// ([`FailureReason::ServerDidNotPostProcess`]): it names no provider
    /// and no model, since none was asked.
    pub fn server_did_not() -> Self {
        Self {
            reason: FailureReason::ServerDidNotPostProcess,
            provider: None,
            model: None,
            seconds: None,
        }
    }

    /// The notice's detail: a JSON object (see the module's documentation),
    /// or `None` for [`FailureReason::Unknown`].
    pub fn notice_detail(&self) -> Option<String> {
        let reason = self.reason.name()?;
        let mut detail = serde_json::Map::new();
        detail.insert("reason".to_string(), reason.into());
        if let Some((id, label)) = &self.provider {
            detail.insert("providerId".to_string(), id.as_str().into());
            detail.insert("provider".to_string(), label.as_str().into());
        }
        if let Some(model) = &self.model {
            detail.insert("model".to_string(), model.as_str().into());
        }
        match &self.reason {
            FailureReason::Timeout => {
                if let Some(seconds) = self.seconds {
                    detail.insert("seconds".to_string(), seconds.into());
                }
            }
            FailureReason::Status(status) => {
                detail.insert("status".to_string(), (*status).into());
            }
            FailureReason::Other(error) => {
                detail.insert("error".to_string(), error.as_str().into());
            }
            _ => {}
        }
        Some(serde_json::Value::Object(detail).to_string())
    }

    /// [`Self::notice_detail`]'s fields; none for a reason not known.
    fn detail_fields(&self) -> serde_json::Map<String, serde_json::Value> {
        self.notice_detail()
            .and_then(|detail| serde_json::from_str::<serde_json::Value>(&detail).ok())
            .and_then(|detail| match detail {
                serde_json::Value::Object(fields) => Some(fields),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The notice `code` from `source` that says this failure's reason.
    pub fn notice(&self, code: NoticeCode, source: NoticeSource) -> Notice {
        Notice::new(code, source).with_detail(self.notice_detail())
    }

    /// DanyWhere: History's wand with the profile of the entry's
    /// application failed: nothing was sent, that profile is gone.
    pub fn profile_gone() -> Self {
        Self {
            reason: FailureReason::ProfileGone,
            ..Self::unknown()
        }
    }

    /// DanyWhere: [`Self::notice`] for a post-processing that ran with the
    /// profile named `profile` rather than the one in use (History's wand
    /// with the profile of the entry's application): its detail names it
    /// as `profile`, beside the reason where one is known.
    pub fn notice_in_profile(
        &self,
        code: NoticeCode,
        source: NoticeSource,
        profile: &str,
    ) -> Notice {
        let mut detail = self.detail_fields();
        detail.insert("profile".to_string(), profile.into());
        Notice::new(code, source).with_detail(serde_json::Value::Object(detail).to_string())
    }

    /// DanyWhere: [`Self::notice`] for a dictation with text pieces that
    /// didn't go in ([`PiecesKept`]). Its detail says how as `pieces_kept`,
    /// beside the reason.
    pub fn notice_with_pieces_kept(
        &self,
        code: NoticeCode,
        source: NoticeSource,
        kept: PiecesKept,
    ) -> Notice {
        let mut detail = self.detail_fields();
        detail.insert("pieces_kept".to_string(), kept.word().into());
        Notice::new(code, source).with_detail(serde_json::Value::Object(detail).to_string())
    }

    /// DanyWhere: the notice `code` from `source` of a failed rework of the
    /// selected text: nothing was inserted, the selection stays as it was.
    /// Its detail is [`Self::notice_detail`] with `"rework": true` (only
    /// that for a reason not known), which the frontend shows the rework's
    /// text for.
    pub fn rework_notice(&self, code: NoticeCode, source: NoticeSource) -> Notice {
        let mut detail = self.detail_fields();
        detail.insert("rework".to_string(), true.into());
        Notice::new(code, source).with_detail(serde_json::Value::Object(detail).to_string())
    }
}

/// Why a request of `llm_client` failed, from its error text: the status
/// and body of an error answer (`llm_client::STATUS_ERROR_PREFIX`), the
/// kinds `llm_client::report_reqwest_error` names, or a truncated answer
/// (`llm_client::TRUNCATED_ERROR_PREFIX`). `api_key_set`: whether the
/// request carried an API key, which tells a missing key from a refused one.
///
/// DanyWhere (the post-processing setup, 2026-11-26): no credit stays the
/// first reason of an error answer; then ChatGPT's plan, OpenRouter's limits
/// (the free models' day, the key's own limit, a busy free model), the
/// missing model and the refused key, and a 429 left over is a rate limit.
/// Each looks for its own marker, so none takes another's answer.
pub fn classify_llm_error(error: &str, api_key_set: bool) -> FailureReason {
    if error.trim_start().starts_with(SIGN_IN_EXPIRED_PREFIX) {
        return FailureReason::SignInExpired;
    }
    if error.trim_start().starts_with(PLAN_NOT_ELIGIBLE_PREFIX) {
        return FailureReason::PlanNotEligible;
    }
    if let Some(answer) = error.strip_prefix(STATUS_ERROR_PREFIX) {
        // "404 Not Found: {body}"
        let digits: String = answer.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(status) = digits.parse::<u16>() {
            let body = answer.split_once(": ").map_or("", |(_, body)| body);
            if says_no_credit(status, body) {
                return FailureReason::NoCredit;
            }
            if let Some(reason) = chatgpt_plan_reason(body) {
                return reason;
            }
            if body.contains(FREE_DAILY_LIMIT_MARKER) {
                return FailureReason::FreeDailyLimit;
            }
            if body.contains(KEY_LIMIT_MARKER) {
                return FailureReason::KeyLimit;
            }
            if says_free_model_busy(status, body) {
                return FailureReason::FreeBusy;
            }
            if names_a_missing_model(status, body) {
                return FailureReason::ModelNotFound;
            }
            if matches!(status, 401 | 403) {
                return if api_key_set {
                    FailureReason::KeyRefused
                } else {
                    FailureReason::NoApiKey
                };
            }
            if status == 429 {
                return FailureReason::RateLimited;
            }
            return FailureReason::Status(status);
        }
    }
    // A failed stream carries ChatGPT's code without a status.
    if let Some(reason) = chatgpt_plan_reason(error) {
        return reason;
    }
    if error.starts_with(TRUNCATED_ERROR_PREFIX) {
        return FailureReason::Truncated;
    }
    let kinds = transport_kinds(error);
    if kinds.contains(&"connect") {
        return FailureReason::Unreachable;
    }
    if kinds.contains(&"timeout") {
        return FailureReason::Timeout;
    }
    FailureReason::other(error)
}

/// DanyWhere: [`classify_llm_error`] for a request to `provider_id`. For
/// the model on this computer an answer cut off at its limit, or a request
/// its context can't hold (Sharplight's `context_length_exceeded`), is a
/// dictation too long for it (user, 2026-12-05 16:32, option a of the time
/// limit's session): its answer limit grows with the dictation up to the
/// context (`llm_timeouts::local_answer_limit`), so only a request past
/// what it holds ends there. An answer or an error that says memory was
/// missing is [`FailureReason::TooLittleMemory`] (`memory_shortage`).
/// Its other error answer with a status of 500 to 599
/// and a message is [`FailureReason::Other`] with the message, shortened
/// and cleaned ([`FailureReason::other`]); without one it stays the
/// status. Other providers keep their reasons.
pub fn classify_provider_error(provider_id: &str, error: &str, api_key_set: bool) -> FailureReason {
    let reason = classify_llm_error(error, api_key_set);
    if provider_id != crate::settings::LOCAL_MODEL_PROVIDER_ID {
        return reason;
    }
    let context_exceeded =
        error_status(error) == Some(400) && error.contains(CONTEXT_LENGTH_EXCEEDED);
    if reason == FailureReason::Truncated || context_exceeded {
        return FailureReason::TooLongForLocalModel;
    }
    // DanyWhere: another program holds the graphics memory; the helper's
    // answer or its end while it loaded says so (`memory_shortage`).
    if crate::memory_shortage::says_too_little_memory(error) {
        return FailureReason::TooLittleMemory;
    }
    // DanyWhere: the helper's 5xx says why the model can't run
    // ("Insufficient Memory"), which "status 500" doesn't.
    if let FailureReason::Status(500..=599) = reason {
        if let Some(message) = error_message(error) {
            return FailureReason::other(&message);
        }
    }
    reason
}

/// The message of an error answer in `llm_client`'s form: OpenAI's
/// `{"error":{"message":…}}` (Sharplight's endpoints), a `message` of its
/// own or an `error` that is a text; `None` for a body without one, or one
/// that is blank.
fn error_message(error: &str) -> Option<String> {
    let answer = error.strip_prefix(STATUS_ERROR_PREFIX)?;
    let (_, body) = answer.split_once(": ")?;
    let body: serde_json::Value = serde_json::from_str(body).ok()?;
    let message = body
        .pointer("/error/message")
        .or_else(|| body.get("message"))
        .or_else(|| body.get("error"))?
        .as_str()?
        .trim();
    (!message.is_empty()).then(|| message.to_string())
}

/// The code of an OpenAI-compatible error answer for a request longer than
/// the model's context (Sharplight's `PromptTooLongException`, OpenAI's own).
const CONTEXT_LENGTH_EXCEEDED: &str = "\"context_length_exceeded\"";

/// The status of an error answer in `llm_client`'s form
/// (`llm_client::STATUS_ERROR_PREFIX`), e.g. 429.
pub fn error_status(error: &str) -> Option<u16> {
    let answer = error.strip_prefix(STATUS_ERROR_PREFIX)?;
    let digits: String = answer.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// DanyWhere (2026-11-27): whether a failed OpenRouter request may have met
/// the free models' daily limit though its answer doesn't say so: a 429
/// whose reason [`classify_llm_error`] ranks after that limit (OpenRouter's
/// "Rate limit exceeded" without `free-models-per-day`, a busy free model).
/// The key info then tells (`free_requests_remaining`, strand L).
pub fn may_be_free_daily_limit(error: &str, reason: &FailureReason) -> bool {
    error_status(error) == Some(429) && ranks_after_free_daily_limit(reason)
}

/// `reason` once OpenRouter's key info said how many free requests are
/// left today: none makes it [`FailureReason::FreeDailyLimit`], unless the
/// answer named a reason ranked before that limit (no credit first, then
/// ChatGPT's plan).
pub fn with_free_requests_left(reason: FailureReason, remaining: Option<u32>) -> FailureReason {
    if remaining == Some(0) && ranks_after_free_daily_limit(&reason) {
        FailureReason::FreeDailyLimit
    } else {
        reason
    }
}

/// The reasons [`classify_llm_error`] gives an error answer after the free
/// models' daily limit: the key's own limit, a busy free model, a missing
/// model, a refused key, a rate limit, another status.
fn ranks_after_free_daily_limit(reason: &FailureReason) -> bool {
    matches!(
        reason,
        FailureReason::KeyLimit
            | FailureReason::FreeBusy
            | FailureReason::ModelNotFound
            | FailureReason::KeyRefused
            | FailureReason::NoApiKey
            | FailureReason::RateLimited
            | FailureReason::Status(_)
    )
}

impl FailureReason {
    /// The reason's name in a notice's detail (the module's table), or
    /// `None` for [`FailureReason::Unknown`].
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            FailureReason::NotSetUp => "not-set-up",
            FailureReason::NoProvider => "no-provider",
            FailureReason::NoModel => "no-model",
            FailureReason::NoPrompt => "no-prompt",
            FailureReason::NoApiKey => "no-api-key",
            FailureReason::NoSignIn => "no-sign-in",
            FailureReason::KeyRefused => "key-refused",
            FailureReason::NoCredit => "no-credit",
            FailureReason::FreeDailyLimit => "free-daily-limit",
            FailureReason::KeyLimit => "key-limit",
            FailureReason::FreeBusy => "free-busy",
            FailureReason::PlanLimit => "plan-limit",
            FailureReason::PlanNotEligible => "plan-not-eligible",
            FailureReason::SignInExpired => "sign-in-expired",
            FailureReason::RateLimited => "rate-limited",
            FailureReason::ModelNotFound => "model-not-found",
            FailureReason::Unreachable => "unreachable",
            FailureReason::Timeout => "timeout",
            FailureReason::Status(_) => "status",
            FailureReason::EmptyReply => "empty-reply",
            FailureReason::Truncated => "truncated",
            FailureReason::ImplausibleReply => "implausible-reply",
            FailureReason::TooLongForLocalModel => "too-long-for-local-model",
            FailureReason::Unavailable => "unavailable",
            FailureReason::LocalModelMissing => "local-model-missing",
            FailureReason::TooLittleMemory => "too-little-memory",
            FailureReason::ServerDidNotPostProcess => "server-did-not-post-process",
            FailureReason::ProfileGone => "profile-gone",
            FailureReason::Other(_) => "other",
            FailureReason::Unknown => return None,
        })
    }

    /// DanyWhere: the reason named `name` in a notice's detail, the
    /// inverse of [`Self::name`]; `None` for a name this build doesn't
    /// know. A status or an error isn't in the name: `status` reads as
    /// status 0, `other` with no error (`failed_request::FailedRequest::inferred`
    /// needs the kind alone).
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "not-set-up" => FailureReason::NotSetUp,
            "no-provider" => FailureReason::NoProvider,
            "no-model" => FailureReason::NoModel,
            "no-prompt" => FailureReason::NoPrompt,
            "no-api-key" => FailureReason::NoApiKey,
            "no-sign-in" => FailureReason::NoSignIn,
            "key-refused" => FailureReason::KeyRefused,
            "no-credit" => FailureReason::NoCredit,
            "free-daily-limit" => FailureReason::FreeDailyLimit,
            "key-limit" => FailureReason::KeyLimit,
            "free-busy" => FailureReason::FreeBusy,
            "plan-limit" => FailureReason::PlanLimit,
            "plan-not-eligible" => FailureReason::PlanNotEligible,
            "sign-in-expired" => FailureReason::SignInExpired,
            "rate-limited" => FailureReason::RateLimited,
            "model-not-found" => FailureReason::ModelNotFound,
            "unreachable" => FailureReason::Unreachable,
            "timeout" => FailureReason::Timeout,
            "status" => FailureReason::Status(0),
            "empty-reply" => FailureReason::EmptyReply,
            "truncated" => FailureReason::Truncated,
            "implausible-reply" => FailureReason::ImplausibleReply,
            "too-long-for-local-model" => FailureReason::TooLongForLocalModel,
            "unavailable" => FailureReason::Unavailable,
            "local-model-missing" => FailureReason::LocalModelMissing,
            "too-little-memory" => FailureReason::TooLittleMemory,
            "server-did-not-post-process" => FailureReason::ServerDidNotPostProcess,
            "profile-gone" => FailureReason::ProfileGone,
            "other" => FailureReason::Other(String::new()),
            _ => return None,
        })
    }

    /// [`FailureReason::Other`] with `error`, shortened to
    /// [`MAX_ERROR_CHARS`].
    pub fn other(error: &str) -> Self {
        let error = redact_secrets(error.trim());
        let error = error.as_str();
        if error.chars().count() <= MAX_ERROR_CHARS {
            return Self::Other(error.to_string());
        }
        let mut short: String = error.chars().take(MAX_ERROR_CHARS - 1).collect();
        short.push('…');
        Self::Other(short)
    }
}

/// `text` (an error, e.g. a provider's answer) without what identifies the
/// account or its key: the value of every `user_id` (OpenRouter puts the
/// account's id into its error answers; strand L, 2026-11-26) and OpenRouter
/// key fragments (`sk-or-…`). For a notice's detail and the log.
pub fn redact_secrets(text: &str) -> String {
    static USER_ID: OnceLock<Option<Regex>> = OnceLock::new();
    static OPENROUTER_KEY: OnceLock<Option<Regex>> = OnceLock::new();
    // Also inside a provider's raw answer quoted as a string (`\"user_id\"`).
    let user_id = USER_ID
        .get_or_init(|| Regex::new(r#"(\\?"user_id\\?"\s*:\s*\\?")[^"\\]*"#).ok())
        .as_ref();
    let key = OPENROUTER_KEY
        .get_or_init(|| Regex::new(r"sk-or-[A-Za-z0-9_\-]+").ok())
        .as_ref();
    let text = match user_id {
        Some(pattern) => pattern.replace_all(text, "${1}[REDACTED]").into_owned(),
        None => text.to_string(),
    };
    match key {
        Some(pattern) => pattern.replace_all(&text, "sk-or-[REDACTED]").into_owned(),
        None => text,
    }
}

/// OpenRouter's daily limit of the free models ("Limits" page: 50 requests
/// a day below 10 credits bought, 1000 from then on).
const FREE_DAILY_LIMIT_MARKER: &str = "free-models-per-day";

/// OpenRouter's limit of the key itself: "`openrouter_key_limit` means the
/// API key's credit limit is exhausted" ("Limits" page).
const KEY_LIMIT_MARKER: &str = "openrouter_key_limit";

/// ChatGPT's codes for the plan ("Sign in with ChatGPT", errors and
/// recovery; the trial's script `…_chatgpt-anmeldung.py`): the usage limit
/// (429), a plan apps may not use (403), and a sign-in no longer valid
/// (401, "sign in again after a confirmed revocation").
fn chatgpt_plan_reason(text: &str) -> Option<FailureReason> {
    if text.contains("subscription_sharing_usage_limit_exceeded") {
        Some(FailureReason::PlanLimit)
    } else if text.contains("subscription_sharing_user_not_eligible") {
        Some(FailureReason::PlanNotEligible)
    } else if text.contains("subscription_sharing_invalid_user") {
        Some(FailureReason::SignInExpired)
    } else {
        None
    }
}

/// Whether a 429 says a free model of OpenRouter is busy at its provider
/// (2026-11-26: "google/gemma-4-26b-a4b-it:free is temporarily rate-limited
/// upstream", `limit_source` `upstream_provider_shared_pool`, without
/// `retry-after`): the free models share their provider's pool with
/// everyone. A paid model limited upstream is a rate limit.
fn says_free_model_busy(status: u16, body: &str) -> bool {
    status == 429
        && (body.contains("upstream_provider_shared_pool")
            || (body.contains("rate-limited upstream") && body.contains(":free")))
}

/// Whether an error answer says the account has no credit left (user,
/// 2026-11-26, after Anthropic's answer showed only as "HTTP status 400"):
/// every 402 Payment Required (OpenRouter, DeepSeek), Anthropic's 400
/// "credit balance is too low", OpenAI's `insufficient_quota` (a 429, unlike
/// its rate limits) and "insufficient balance" (z.ai). Checked before the
/// other reasons, since topping up is what helps. DanyWhere (2026-11-26):
/// not a 402 that names OpenRouter's limit of the free models' day or of
/// the key itself, which have reasons of their own.
fn says_no_credit(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    if body.contains(FREE_DAILY_LIMIT_MARKER) || body.contains(KEY_LIMIT_MARKER) {
        return false;
    }
    status == 402
        || body.contains("credit balance is too low")
        || body.contains("insufficient_quota")
        || body.contains("insufficient credits")
        || body.contains("insufficient balance")
}

/// Whether an error answer says the provider doesn't have the model:
/// OpenAI and the providers that answer as it does say `model_not_found`
/// (also with 400 or 403), Ollama "model '…' not found", Anthropic a 404
/// about "model: …", OpenRouter "… is not a valid model ID". A 404 that
/// names no model is a wrong address, not a missing model.
fn names_a_missing_model(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    body.contains("model_not_found")
        || (body.contains("model")
            && (status == 404
                || body.contains("not found")
                || body.contains("does not exist")
                || body.contains("not a valid model")))
}

/// The kinds `llm_client::report_reqwest_error` names in its error text,
/// "… (kind: connect, request, url: …): …".
fn transport_kinds(error: &str) -> Vec<&str> {
    const MARKER: &str = "(kind: ";
    let Some(start) = error.find(MARKER) else {
        return Vec::new();
    };
    let rest = &error[start + MARKER.len()..];
    let end = [rest.find(", url: "), rest.find(')')]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(rest.len());
    rest[..end].split(", ").collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;
    use serde_json::{json, Value};

    const OLLAMA_404: &str = r#"API request failed with status 404 Not Found: {"error":{"message":"model 'gemma4-12b-qat' not found","type":"not_found_error","param":null,"code":null}}"#;
    const OPENAI_404: &str = r#"API request failed with status 404 Not Found: {"error":{"message":"The model `gpt-9` does not exist or you do not have access to it.","type":"invalid_request_error","param":null,"code":"model_not_found"}}"#;
    const ANTHROPIC_404: &str = r#"API request failed with status 404 Not Found: {"type":"error","error":{"type":"not_found_error","message":"model: claude-nothing"}}"#;
    const OPENROUTER_400: &str = r#"API request failed with status 400 Bad Request: {"error":{"message":"nothing/model is not a valid model ID","code":400}}"#;
    const WRONG_PATH_404: &str = "API request failed with status 404 Not Found: 404 page not found";
    const KEY_401: &str = r#"API request failed with status 401 Unauthorized: {"error":{"message":"Incorrect API key provided: sk-****. You can find your API key at https://platform.openai.com/account/api-keys.","type":"invalid_request_error","param":null,"code":"invalid_api_key"}}"#;
    const FORBIDDEN_403: &str = "API request failed with status 403 Forbidden: forbidden";
    const SERVER_500: &str =
        "API request failed with status 500 Internal Server Error: something broke";
    const RATE_429: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"Rate limit reached for gpt-5 in organization org-x on tokens per min (TPM): Limit 30000, Used 30000, Requested 900. Please try again in 1.8s.","type":"tokens","param":null,"code":"rate_limit_exceeded"}}"#;
    const ANTHROPIC_RATE_429: &str = r#"API request failed with status 429 Too Many Requests: {"type":"error","error":{"type":"rate_limit_error","message":"This request would exceed the rate limit for your organization of 50 requests per minute."}}"#;
    /// The answer DanyWhere's log showed on 2026-11-26, word for word.
    const ANTHROPIC_NO_CREDIT: &str = r#"API request failed with status 400 Bad Request: {"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits."},"request_id":"req_011ChRweqaxNgJyv6HyXKRtY"}"#;
    const OPENAI_NO_CREDIT: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"You exceeded your current quota, please check your plan and billing details. For more information on this error, read the docs: https://platform.openai.com/docs/guides/error-codes/api-errors.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#;
    const OPENROUTER_402: &str = r#"API request failed with status 402 Payment Required: {"error":{"message":"Insufficient credits. Add more using https://openrouter.ai/settings/credits","code":402}}"#;
    const ZAI_NO_BALANCE: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"code":"1113","message":"Insufficient balance or no resource package. Please recharge."}}"#;
    const REFUSED: &str = "HTTP request failed (kind: request, connect, url: http://127.0.0.1:9/chat/completions): caused by: error sending request -> client error (Connect) -> tcp connect error -> Connection refused (os error 61)";
    const UNKNOWN_HOST: &str = "HTTP request failed (kind: request, connect, url: https://no-such-host.invalid/v1/chat/completions): caused by: error sending request -> client error (Connect) -> dns error -> failed to lookup address information: nodename nor servname provided, or not known";
    const TIMED_OUT: &str = "HTTP request failed (kind: request, timeout, url: http://127.0.0.1:9/chat/completions): caused by: operation timed out";
    const TRUNCATED: &str = "Response was truncated at the provider's output token limit";
    const ANTHROPIC_TRUNCATED: &str = "Response was truncated at the 4096 token limit";

    // DanyWhere: a post-processing through a DanyWhere server
    // (`post_process_place`).
    #[test]
    fn a_failure_on_a_server_names_what_computed_there() {
        use crate::post_process_job::JobModel;
        use crate::settings::Secret;
        use std::time::Duration;
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "anthropic".to_string();
        settings
            .post_process_models
            .insert("anthropic".to_string(), "claude-haiku-5-5".to_string());
        let limit = Duration::from_secs(42);

        // A model of the server's own: no provider, and its id as the model.
        let own = JobModel::Own {
            id: "gemma-4-12b".to_string(),
        };
        let failure =
            PostProcessFailure::on_server(&settings, &own, FailureReason::EmptyReply, limit);
        assert_eq!(failure.reason, FailureReason::EmptyReply);
        assert_eq!(failure.provider, None);
        assert_eq!(failure.model.as_deref(), Some("gemma-4-12b"));
        assert_eq!(failure.seconds, None);
        // A timeout names the time the job was given.
        let failure = PostProcessFailure::on_server(&settings, &own, FailureReason::Timeout, limit);
        assert_eq!(failure.seconds, Some(42));
        assert_eq!(failure.provider, None);
        assert_eq!(failure.model.as_deref(), Some("gemma-4-12b"));

        // Handed on: the profile's provider and model, as from this computer.
        let handed_on = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        };
        let failure =
            PostProcessFailure::on_server(&settings, &handed_on, FailureReason::KeyRefused, limit);
        assert_eq!(
            failure,
            PostProcessFailure::new(&settings, FailureReason::KeyRefused)
        );
        let failure =
            PostProcessFailure::on_server(&settings, &handed_on, FailureReason::Timeout, limit);
        assert_eq!(failure.seconds, Some(42));
        assert_eq!(
            failure.provider.as_ref().map(|(id, _)| id.as_str()),
            Some("anthropic")
        );
        // Never the key.
        assert!(!format!("{failure:?}").contains("sk-ant-secret"));
    }

    #[test]
    fn a_server_that_did_not_post_process_names_no_provider() {
        let failure = PostProcessFailure::server_did_not();
        assert_eq!(failure.reason, FailureReason::ServerDidNotPostProcess);
        assert_eq!(failure.provider, None);
        assert_eq!(failure.model, None);
        assert_eq!(failure.seconds, None);
        let detail: Value =
            serde_json::from_str(&failure.notice_detail().expect("a detail")).unwrap();
        assert_eq!(detail, json!({"reason": "server-did-not-post-process"}));
    }

    #[test]
    fn a_model_the_provider_doesn_t_have_is_named_as_such() {
        for error in [OLLAMA_404, OPENAI_404, ANTHROPIC_404, OPENROUTER_400] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::ModelNotFound,
                "{error}"
            );
        }
        // Also without a key: the provider answered about the model.
        assert_eq!(
            classify_llm_error(OLLAMA_404, false),
            FailureReason::ModelNotFound
        );
    }

    #[test]
    fn a_404_that_names_no_model_is_its_status() {
        assert_eq!(
            classify_llm_error(WRONG_PATH_404, false),
            FailureReason::Status(404)
        );
    }

    #[test]
    fn a_refusal_is_a_missing_key_without_one_and_a_refused_key_with_one() {
        assert_eq!(classify_llm_error(KEY_401, false), FailureReason::NoApiKey);
        assert_eq!(classify_llm_error(KEY_401, true), FailureReason::KeyRefused);
        assert_eq!(
            classify_llm_error(FORBIDDEN_403, true),
            FailureReason::KeyRefused
        );
        assert_eq!(
            classify_llm_error(FORBIDDEN_403, false),
            FailureReason::NoApiKey
        );
    }

    #[test]
    fn another_status_is_named_by_its_number() {
        assert_eq!(
            classify_llm_error(SERVER_500, true),
            FailureReason::Status(500)
        );
    }

    // ---- The reasons of the post-processing setup (2026-11-26) -------------
    //
    // Wordings: the trial of 2026-11-26 (sidecar note
    // `2026-11-26_1955_nachbearbeitung-versuche`, sections 3 and 4, its
    // results word for word, an organization id replaced), OpenRouter's
    // "Limits" and "Errors and Debugging" pages and OpenAI's error codes for
    // "Sign in with ChatGPT" (the trial's script `…_chatgpt-anmeldung.py`).

    /// OpenRouter, 2026-11-26 20:19: a free Gemma model, word for word up to
    /// where the trial's record ends (it keeps 400 characters), then closed.
    const OPENROUTER_FREE_BUSY: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"google/gemma-4-26b-a4b-it:free is temporarily rate-limited upstream. Please retry shortly, or add your own provider key to use your own limits: https://openrouter.ai/workspaces/default/byok","provider_name":"Google AI Studio","is_byok":false,"provider_error_code":"429","limit_source":"upstream_provider_shared_pool"}}}"#;
    /// OpenRouter's daily limit of the free models (50 a day below 10
    /// credits bought, "Limits" page), as clients quote it.
    const OPENROUTER_FREE_DAILY: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day","code":429,"metadata":{"headers":{"X-RateLimit-Limit":"50","X-RateLimit-Remaining":"0","X-RateLimit-Reset":"1795392000000"},"provider_name":null}}}"#;
    /// The same limit as a 402, as one client reports it.
    const OPENROUTER_FREE_DAILY_402: &str = r#"API request failed with status 402 Payment Required: {"error":{"message":"Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day","code":402}}"#;
    /// OpenRouter's key limit: "`openrouter_key_limit` means the API key's
    /// credit limit is exhausted" (402 on the "Limits" page; its section on
    /// budgets names a 403). The message isn't documented; the
    /// `limit_source` is what counts.
    const OPENROUTER_KEY_LIMIT: &str = r#"API request failed with status 402 Payment Required: {"error":{"code":402,"message":"Key limit exceeded","metadata":{"error_type":"payment_required","limit_source":"openrouter_key_limit","limit_remaining":0}}}"#;
    const OPENROUTER_KEY_LIMIT_403: &str = r#"API request failed with status 403 Forbidden: {"error":{"code":403,"message":"Key limit exceeded","metadata":{"limit_source":"openrouter_key_limit"}}}"#;
    /// OpenRouter's own rate limit ("Errors and Debugging", word for word).
    const OPENROUTER_RATE_429: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"code":429,"message":"Rate limit exceeded","metadata":{"error_type":"rate_limit_exceeded"}}}"#;
    /// Groq, 2026-11-26 20:52, word for word but the organization id.
    const GROQ_TPM: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"Rate limit reached for model `openai/gpt-oss-120b` in organization `org_test` service tier `on_demand` on tokens per minute (TPM): Limit 8000, Used 5959, Requested 3039. Please try again in 7.485s. Need more tokens? Upgrade to Dev Tier today at https://console.groq.com/settings/billing","type":"tokens","code":"rate_limit_exceeded"}}"#;
    /// ChatGPT's plan limit, as an error answer and as a failed stream
    /// (`response.failed`, the trial script's test).
    const CHATGPT_PLAN_LIMIT: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"limit"}}"#;
    const CHATGPT_PLAN_LIMIT_STREAM: &str = r#"Responses stream failed: {"code":"subscription_sharing_usage_limit_exceeded","message":"limit"}"#;
    const CHATGPT_NOT_ELIGIBLE: &str = r#"API request failed with status 403 Forbidden: {"error":{"code":"subscription_sharing_user_not_eligible","message":"not eligible"}}"#;
    const CHATGPT_INVALID_USER: &str = r#"API request failed with status 401 Unauthorized: {"error":{"code":"subscription_sharing_invalid_user","message":"invalid user"}}"#;

    #[test]
    fn openrouters_free_models_say_busy_or_used_up_for_the_day() {
        assert_eq!(
            classify_llm_error(OPENROUTER_FREE_BUSY, true),
            FailureReason::FreeBusy
        );
        // The day's limit, also as a 402: not "no credit".
        for error in [OPENROUTER_FREE_DAILY, OPENROUTER_FREE_DAILY_402] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::FreeDailyLimit,
                "{error}"
            );
        }
    }

    #[test]
    fn openrouters_key_limit_is_not_the_accounts_credit() {
        for error in [OPENROUTER_KEY_LIMIT, OPENROUTER_KEY_LIMIT_403] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::KeyLimit,
                "{error}"
            );
        }
        // OpenRouter's account without credit stays "no credit".
        assert_eq!(
            classify_llm_error(OPENROUTER_402, true),
            FailureReason::NoCredit
        );
    }

    #[test]
    fn a_rate_limit_says_wait() {
        for error in [RATE_429, ANTHROPIC_RATE_429, GROQ_TPM, OPENROUTER_RATE_429] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::RateLimited,
                "{error}"
            );
        }
        // A 429 that says the credit is gone stays "no credit".
        for error in [OPENAI_NO_CREDIT, ZAI_NO_BALANCE] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::NoCredit,
                "{error}"
            );
        }
    }

    #[test]
    fn the_chatgpt_plan_says_its_limit_and_whether_it_may_be_used() {
        for error in [CHATGPT_PLAN_LIMIT, CHATGPT_PLAN_LIMIT_STREAM] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::PlanLimit,
                "{error}"
            );
        }
        // A 403, but not a refused key.
        assert_eq!(
            classify_llm_error(CHATGPT_NOT_ELIGIBLE, true),
            FailureReason::PlanNotEligible
        );
        // Strand C's sign-in names it so when the token exchange says it.
        assert_eq!(
            classify_llm_error(
                "plan-not-eligible: this ChatGPT plan can't be used by apps",
                true
            ),
            FailureReason::PlanNotEligible
        );
    }

    #[test]
    fn an_expired_sign_in_asks_to_sign_in_again() {
        assert_eq!(
            classify_llm_error("sign-in-expired: invalid_grant", true),
            FailureReason::SignInExpired
        );
        assert_eq!(
            classify_llm_error(
                &format!("{SIGN_IN_EXPIRED_PREFIX} refresh_token_expired"),
                false
            ),
            FailureReason::SignInExpired
        );
        // A 401, but no missing key: the sign-in has to be renewed.
        assert_eq!(
            classify_llm_error(CHATGPT_INVALID_USER, true),
            FailureReason::SignInExpired
        );
    }

    /// OpenRouter's answers carry the account's id (strand L, 2026-11-26).
    const WITH_USER_ID: &str = r#"Responses stream failed: {"error":{"message":"Unexpected upstream answer","code":500,"metadata":{"provider_name":"Chutes"}},"user_id":"user_2xYz0123456789AbCdEf"}"#;

    #[test]
    fn the_accounts_id_and_key_never_reach_the_notice() {
        let FailureReason::Other(error) = classify_llm_error(WITH_USER_ID, true) else {
            panic!("expected Other");
        };
        assert!(!error.contains("user_2xYz0123456789AbCdEf"), "{error}");
        assert!(error.contains("user_id"), "the field stays: {error}");
        // Also escaped inside a provider's raw answer, and a key fragment.
        let redacted = redact_secrets(
            r#"{"metadata":{"raw":"{\"user_id\":\"user_2abc\",\"key\":\"sk-or-v1-0123456789abcdef\"}"},"user_id": "user_2def"}"#,
        );
        assert!(!redacted.contains("user_2abc"), "{redacted}");
        assert!(!redacted.contains("user_2def"), "{redacted}");
        assert!(!redacted.contains("0123456789abcdef"), "{redacted}");
        assert!(redacted.contains("sk-or-"), "{redacted}");
        // Nothing else changes.
        assert_eq!(redact_secrets(GROQ_TPM), GROQ_TPM);
        // A busy free model with the account's id is still busy.
        let busy = OPENROUTER_FREE_BUSY.replace(
            r#""limit_source""#,
            r#""user_id":"user_2xYz","limit_source""#,
        );
        assert_eq!(classify_llm_error(&busy, true), FailureReason::FreeBusy);
    }

    #[test]
    fn the_status_of_an_error_answer_is_read() {
        assert_eq!(error_status(OPENROUTER_RATE_429), Some(429));
        assert_eq!(error_status(OPENROUTER_402), Some(402));
        assert_eq!(error_status(SERVER_500), Some(500));
        assert_eq!(error_status(REFUSED), None);
        assert_eq!(error_status(TRUNCATED), None);
    }

    #[test]
    fn a_429_may_be_the_daily_limit_unless_its_answer_names_a_reason_before_it() {
        for error in [OPENROUTER_RATE_429, OPENROUTER_FREE_BUSY] {
            assert!(
                may_be_free_daily_limit(error, &classify_llm_error(error, true)),
                "{error}"
            );
        }
        // No credit comes first, the plan's limit too, and the day's limit
        // is already named; another status is no daily limit.
        for error in [
            OPENAI_NO_CREDIT,
            CHATGPT_PLAN_LIMIT,
            OPENROUTER_FREE_DAILY,
            SERVER_500,
            OPENROUTER_FREE_DAILY_402,
        ] {
            assert!(
                !may_be_free_daily_limit(error, &classify_llm_error(error, true)),
                "{error}"
            );
        }
    }

    #[test]
    fn no_free_request_left_makes_a_429_the_daily_limit_after_no_credit() {
        for reason in [
            FailureReason::RateLimited,
            FailureReason::FreeBusy,
            FailureReason::KeyLimit,
        ] {
            assert_eq!(
                with_free_requests_left(reason.clone(), Some(0)),
                FailureReason::FreeDailyLimit,
                "{reason:?}"
            );
            // Requests left, or nothing said about them: as it was.
            for remaining in [Some(1), Some(950), None] {
                assert_eq!(
                    with_free_requests_left(reason.clone(), remaining),
                    reason,
                    "{reason:?} {remaining:?}"
                );
            }
        }
        for first in [
            FailureReason::NoCredit,
            FailureReason::PlanLimit,
            FailureReason::SignInExpired,
        ] {
            assert_eq!(
                with_free_requests_left(first.clone(), Some(0)),
                first,
                "{first:?}"
            );
        }
    }

    #[test]
    fn the_new_reasons_have_their_names() {
        let names = [
            (FailureReason::FreeDailyLimit, "free-daily-limit"),
            (FailureReason::KeyLimit, "key-limit"),
            (FailureReason::FreeBusy, "free-busy"),
            (FailureReason::PlanLimit, "plan-limit"),
            (FailureReason::PlanNotEligible, "plan-not-eligible"),
            (FailureReason::SignInExpired, "sign-in-expired"),
            (FailureReason::RateLimited, "rate-limited"),
        ];
        for (reason, name) in names {
            assert_eq!(reason.name(), Some(name));
        }
        assert_eq!(FailureReason::Unknown.name(), None);
    }

    #[test]
    fn a_used_up_credit_is_named_as_such() {
        // Anthropic's 400 (user, 2026-11-26: "keine Ahnung warum"), OpenAI's
        // 429 `insufficient_quota`, OpenRouter's 402, z.ai's 429.
        for error in [
            ANTHROPIC_NO_CREDIT,
            OPENAI_NO_CREDIT,
            OPENROUTER_402,
            ZAI_NO_BALANCE,
        ] {
            assert_eq!(
                classify_llm_error(error, true),
                FailureReason::NoCredit,
                "{error}"
            );
        }
        // Every 402 Payment Required, whatever its body says.
        assert_eq!(
            classify_llm_error(
                "API request failed with status 402 Payment Required: payment required",
                true
            ),
            FailureReason::NoCredit
        );
        // The provider took the key to look at the account: not a missing key.
        assert_eq!(
            classify_llm_error(ANTHROPIC_NO_CREDIT, false),
            FailureReason::NoCredit
        );
    }

    #[test]
    fn no_connection_is_unreachable_and_no_answer_a_timeout() {
        assert_eq!(
            classify_llm_error(REFUSED, false),
            FailureReason::Unreachable
        );
        assert_eq!(
            classify_llm_error(UNKNOWN_HOST, true),
            FailureReason::Unreachable
        );
        assert_eq!(classify_llm_error(TIMED_OUT, true), FailureReason::Timeout);
    }

    #[test]
    fn a_cut_off_answer_is_truncated() {
        assert_eq!(
            classify_llm_error(TRUNCATED, true),
            FailureReason::Truncated
        );
        assert_eq!(
            classify_llm_error(ANTHROPIC_TRUNCATED, true),
            FailureReason::Truncated
        );
    }

    // ---- The model on this computer: too long for it ----------------------
    //
    // User, 2026-12-05 16:32 (option a of the time limit's session): a
    // dictation that doesn't fit gets a notice of its own, not "cut off".

    /// Sharplight's answer to a prompt its context can't hold
    /// (`PromptTooLongException`, `ApiErrors.WriteAsync`; alpha 639).
    const LOCAL_CONTEXT_400: &str = r#"API request failed with status 400 Bad Request: {"error":{"message":"The prompt has 8420 tokens, but the model context holds at most 8191 (a prompt needs room for at least one generated token).","type":"invalid_request_error","param":null,"code":"context_length_exceeded"}}"#;
    /// OpenAI's answer to the same.
    const OPENAI_CONTEXT_400: &str = r#"API request failed with status 400 Bad Request: {"error":{"message":"This model's maximum context length is 128000 tokens. However, your messages resulted in 130412 tokens. Please reduce the length of the messages.","type":"invalid_request_error","param":"messages","code":"context_length_exceeded"}}"#;

    const LOCAL: &str = crate::settings::LOCAL_MODEL_PROVIDER_ID;

    #[test]
    fn an_answer_of_the_local_model_cut_off_is_a_dictation_too_long_for_it() {
        assert_eq!(
            classify_provider_error(LOCAL, TRUNCATED, false),
            FailureReason::TooLongForLocalModel
        );
    }

    #[test]
    fn a_request_the_local_model_can_t_hold_is_a_dictation_too_long_for_it() {
        assert_eq!(
            classify_provider_error(LOCAL, LOCAL_CONTEXT_400, false),
            FailureReason::TooLongForLocalModel
        );
    }

    #[test]
    fn other_providers_keep_their_reasons_for_the_same_answers() {
        for provider in ["openai", "openrouter", "custom", "anthropic"] {
            assert_eq!(
                classify_provider_error(provider, TRUNCATED, true),
                FailureReason::Truncated,
                "{provider}"
            );
            assert_eq!(
                classify_provider_error(provider, OPENAI_CONTEXT_400, true),
                FailureReason::Status(400),
                "{provider}"
            );
        }
    }

    #[test]
    fn the_local_model_s_other_failures_keep_their_reasons() {
        for (error, reason) in [
            (REFUSED, FailureReason::Unreachable),
            (TIMED_OUT, FailureReason::Timeout),
            (SERVER_500, FailureReason::Status(500)),
            (OPENROUTER_400, FailureReason::ModelNotFound),
        ] {
            assert_eq!(
                classify_provider_error(LOCAL, error, false),
                reason,
                "{error}"
            );
        }
    }

    /// What Sharplight's OpenAI endpoints answer to a model that can't run
    /// (the form of its error answers, as `context_length_exceeded`'s).
    const LOCAL_500_MEMORY: &str = r#"API request failed with status 500 Internal Server Error: {"error":{"message":"Insufficient Memory","type":"server_error","param":null,"code":null}}"#;

    /// Another 500 of the helper, which says nothing of memory.
    const LOCAL_500_OTHER: &str = r#"API request failed with status 500 Internal Server Error: {"error":{"message":"The model's tensor 'a' can't be read","type":"server_error","param":null,"code":null}}"#;

    // The notice says what the helper said, where "status 500" said
    // nothing to the person.
    #[test]
    fn the_local_model_s_error_answer_names_its_message() {
        let reason = classify_provider_error(LOCAL, LOCAL_500_OTHER, false);
        assert_eq!(
            reason,
            FailureReason::Other("The model's tensor 'a' can't be read".to_string())
        );
        let mut settings = get_default_settings();
        settings.post_process_provider_id = LOCAL.to_string();
        let detail = detail_of(&PostProcessFailure::new(&settings, reason));
        assert_eq!(detail["reason"], json!("other"));
        assert_eq!(
            detail["error"],
            json!("The model's tensor 'a' can't be read")
        );
        // Any 5xx, also a message without the envelope.
        assert_eq!(
            classify_provider_error(
                LOCAL,
                r#"API request failed with status 503 Service Unavailable: {"message":"The model is loading"}"#,
                false
            ),
            FailureReason::Other("The model is loading".to_string())
        );
    }

    // A game or another model holds the graphics memory: the helper's
    // answer (Metal, Vulkan, the CPU) and its end while it loaded say so,
    // and the notice names it instead of the helper's English words.
    #[test]
    fn the_local_model_without_memory_is_named_as_such() {
        for error in [
            LOCAL_500_MEMORY,
            r#"API request failed with status 500 Internal Server Error: {"error":{"message":"Insufficient Memory (00000008:kIOGPUCommandBufferCallbackErrorOutOfMemory)","type":"server_error"}}"#,
            r#"API request failed with status 500 Internal Server Error: {"error":{"message":"VulkanException: ErrorOutOfDeviceMemory","type":"server_error"}}"#,
            r#"API request failed with status 503 Service Unavailable: {"message":"Insufficient memory to continue the execution of the program."}"#,
            "The local model's server ended while it was loading (exit status: 1): out of memory",
        ] {
            assert_eq!(
                classify_provider_error(LOCAL, error, false),
                FailureReason::TooLittleMemory,
                "{error}"
            );
        }
        let mut settings = get_default_settings();
        settings.post_process_provider_id = LOCAL.to_string();
        let failure = PostProcessFailure::new(&settings, FailureReason::TooLittleMemory);
        let detail = detail_of(&failure);
        assert_eq!(detail["reason"], json!("too-little-memory"));
        assert_eq!(detail.get("error"), None);
        // Nothing of the answer in a log line that names the reason.
        assert_eq!(format!("{:?}", failure.reason), "TooLittleMemory");
        // History keeps it by its name, and reads it again.
        assert_eq!(
            FailureReason::named("too-little-memory"),
            Some(FailureReason::TooLittleMemory)
        );
    }

    // Similar answers keep what they were: another 500, a missing file, a
    // helper that ended without a word of memory, a request too long; and
    // another provider's 500 that names memory is its status.
    #[test]
    fn similar_answers_are_not_missing_memory() {
        for (error, reason) in [
            (
                LOCAL_500_OTHER,
                FailureReason::Other("The model's tensor 'a' can't be read".to_string()),
            ),
            (SERVER_500, FailureReason::Status(500)),
            (
                "The local model's server ended while it was loading (exit status: 1)",
                FailureReason::Other(
                    "The local model's server ended while it was loading (exit status: 1)"
                        .to_string(),
                ),
            ),
            (
                "The local model Gemma 4 12B is not downloaded",
                FailureReason::Other("The local model Gemma 4 12B is not downloaded".to_string()),
            ),
            (LOCAL_CONTEXT_400, FailureReason::TooLongForLocalModel),
        ] {
            assert_eq!(
                classify_provider_error(LOCAL, error, false),
                reason,
                "{error}"
            );
        }
        for provider in ["openai", "custom"] {
            assert_eq!(
                classify_provider_error(
                    provider,
                    "The local model's server ended while it was loading (exit status: 1): out of memory",
                    true
                ),
                FailureReason::other(
                    "The local model's server ended while it was loading (exit status: 1): out of memory"
                ),
                "{provider}"
            );
        }
    }

    #[test]
    fn the_local_model_s_error_answer_without_a_message_stays_its_status() {
        for (error, status) in [
            (
                "API request failed with status 500 Internal Server Error: ",
                500,
            ),
            (
                "API request failed with status 503 Service Unavailable: {}",
                503,
            ),
            (
                r#"API request failed with status 502 Bad Gateway: {"error":{"message":"  "}}"#,
                502,
            ),
            (SERVER_500, 500),
        ] {
            assert_eq!(
                classify_provider_error(LOCAL, error, false),
                FailureReason::Status(status),
                "{error}"
            );
        }
    }

    #[test]
    fn another_provider_s_error_answer_keeps_its_status() {
        for provider in ["openai", "openrouter", "custom", "anthropic"] {
            assert_eq!(
                classify_provider_error(provider, LOCAL_500_MEMORY, true),
                FailureReason::Status(500),
                "{provider}"
            );
        }
    }

    // The message goes into the notice as `FailureReason::other` takes any
    // raw error: `redact_secrets` removes an account's id and OpenRouter's
    // keys, nothing else, and the rest is cut to `MAX_ERROR_CHARS`.
    #[test]
    fn the_local_model_s_long_message_is_shortened_and_cleaned() {
        let message = format!(
            "Cannot map /home/someone/.local/share/DanyWhere/models/llm/gemma.gguf for someone@example.org (sk-or-v1-abc): {}",
            "x".repeat(300)
        );
        let error = format!(
            "API request failed with status 500 Internal Server Error: {}",
            serde_json::json!({ "error": { "message": message } })
        );
        let FailureReason::Other(shown) = classify_provider_error(LOCAL, &error, false) else {
            panic!("no message: {error}");
        };
        assert_eq!(shown.chars().count(), MAX_ERROR_CHARS, "{shown}");
        assert!(shown.ends_with('…'), "{shown}");
        assert!(shown.starts_with("Cannot map /home/someone/"), "{shown}");
        assert!(!shown.contains("sk-or-v1-abc"), "{shown}");
        assert!(shown.contains("sk-or-[REDACTED]"), "{shown}");
    }

    #[test]
    fn the_notice_names_the_dictation_too_long_for_the_local_model() {
        // The name `src/lib/postProcessFailure.ts` reads.
        let detail = detail_of(&PostProcessFailure::new(
            &custom_settings("gemma-4-12b"),
            FailureReason::TooLongForLocalModel,
        ));
        assert_eq!(detail["reason"], json!("too-long-for-local-model"));
    }

    #[test]
    fn anything_else_keeps_its_raw_error_shortened() {
        assert_eq!(
            classify_llm_error("Invalid authorization header value: failed to parse", true),
            FailureReason::Other("Invalid authorization header value: failed to parse".to_string())
        );
        let long = "x".repeat(MAX_ERROR_CHARS + 50);
        match classify_llm_error(&long, true) {
            FailureReason::Other(error) => {
                assert_eq!(error.chars().count(), MAX_ERROR_CHARS);
                assert!(error.ends_with('…'));
            }
            other => panic!("expected Other, got {other:?}"),
        }
    }

    /// The default settings with provider "custom" (Ollama) and `model`.
    fn custom_settings(model: &str) -> AppSettings {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "custom".to_string();
        settings
            .post_process_models
            .insert("custom".to_string(), model.to_string());
        settings
    }

    fn detail_of(failure: &PostProcessFailure) -> Value {
        let detail = failure.notice_detail().expect("a detail");
        serde_json::from_str(&detail).expect("the detail is JSON")
    }

    /// DanyWhere: a raw error the window shows (the local model's 500 with
    /// its message, a failed stream) may repeat what was dictated: the
    /// notice keeps it, a log line naming the reason with `{:?}` doesn't.
    #[test]
    fn a_raw_error_stays_in_the_notice_and_out_of_the_log() {
        let said = "Die Zitronenfalter tanzen um Mitternacht";
        let error = format!(
            r#"{STATUS_ERROR_PREFIX}500 Internal Server Error: {{"error":{{"message":"{said}"}}}}"#
        );
        let reason =
            classify_provider_error(crate::settings::LOCAL_MODEL_PROVIDER_ID, &error, true);
        let failure = PostProcessFailure::new(&custom_settings("model"), reason.clone());
        assert!(detail_of(&failure)["error"]
            .as_str()
            .is_some_and(|error| error.contains(said)));
        let logged = format!("{reason:?} {failure:?}");
        assert!(!logged.contains("Zitronenfalter"), "{logged}");
        assert!(logged.contains("Other("), "{logged}");
        assert_eq!(format!("{:?}", FailureReason::Status(429)), "Status(429)");
        assert_eq!(format!("{:?}", FailureReason::RateLimited), "RateLimited");
    }

    #[test]
    fn the_detail_names_the_reason_the_provider_and_the_model() {
        let failure = PostProcessFailure::new(
            &custom_settings("gemma4-12b-qat"),
            FailureReason::ModelNotFound,
        );
        assert_eq!(
            detail_of(&failure),
            json!({
                "reason": "model-not-found",
                "providerId": "custom",
                "provider": "Custom",
                "model": "gemma4-12b-qat",
            })
        );
    }

    #[test]
    fn a_timeout_names_the_limit_that_ran_out() {
        // The local model's limit grew with the dictation past the 60 s
        // of the settings.
        let mut settings = custom_settings("gemma-4-12b");
        settings.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        let failure = PostProcessFailure::timed_out(&settings, std::time::Duration::from_secs(386));
        assert_eq!(failure.reason, FailureReason::Timeout);
        assert_eq!(detail_of(&failure)["seconds"], json!(386));
    }

    #[test]
    fn the_detail_carries_what_its_reason_needs() {
        let mut settings = custom_settings("m");
        settings.post_process_timeout_secs = 45;
        assert_eq!(
            detail_of(&PostProcessFailure::new(&settings, FailureReason::Timeout))["seconds"],
            json!(45)
        );
        assert_eq!(
            detail_of(&PostProcessFailure::new(
                &settings,
                FailureReason::Status(503)
            ))["status"],
            json!(503)
        );
        assert_eq!(
            detail_of(&PostProcessFailure::new(
                &settings,
                FailureReason::Other("boom".to_string())
            ))["error"],
            json!("boom")
        );
        let reasons = [
            (FailureReason::NoModel, "no-model"),
            (FailureReason::NoPrompt, "no-prompt"),
            (FailureReason::NoApiKey, "no-api-key"),
            (FailureReason::NoSignIn, "no-sign-in"),
            (FailureReason::KeyRefused, "key-refused"),
            (FailureReason::NoCredit, "no-credit"),
            (FailureReason::Unreachable, "unreachable"),
            (FailureReason::EmptyReply, "empty-reply"),
            (FailureReason::Truncated, "truncated"),
            (FailureReason::Unavailable, "unavailable"),
            (FailureReason::LocalModelMissing, "local-model-missing"),
            (
                FailureReason::ServerDidNotPostProcess,
                "server-did-not-post-process",
            ),
        ];
        for (reason, name) in reasons {
            let detail = detail_of(&PostProcessFailure::new(&settings, reason));
            assert_eq!(detail["reason"], json!(name));
            assert_eq!(detail["provider"], json!("Custom"));
            assert_eq!(detail.get("seconds"), None, "{name}");
        }
    }

    /// Review of 2026-11-27, M2 and M7, as the setup's frontend reads them
    /// (`src/lib/postProcessFailure.ts`): "not set up" names no provider
    /// (nothing the user chose), "no sign-in" names ChatGPT's plan. The
    /// setup's `FailureDto` of both is checked in `post_process_setup`.
    #[test]
    fn the_new_reasons_read_as_the_frontend_expects() {
        let new_install = get_default_settings();
        assert!(new_install.active_post_process_provider().is_some());
        let not_set_up = PostProcessFailure::new(&new_install, FailureReason::NotSetUp);
        assert_eq!(detail_of(&not_set_up), json!({ "reason": "not-set-up" }));

        let mut plan = get_default_settings();
        plan.post_process_provider_id = "chatgpt".to_string();
        plan.post_process_models
            .insert("chatgpt".to_string(), "gpt-6.2-sol".to_string());
        let no_sign_in = PostProcessFailure::new(&plan, FailureReason::NoSignIn);
        assert_eq!(
            detail_of(&no_sign_in),
            json!({
                "reason": "no-sign-in",
                "providerId": "chatgpt",
                "provider": "ChatGPT (subscription)",
                "model": "gpt-6.2-sol"
            })
        );
    }

    #[test]
    fn without_a_provider_or_model_the_detail_leaves_them_out() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "gone".to_string();
        assert_eq!(
            detail_of(&PostProcessFailure::new(
                &settings,
                FailureReason::NoProvider
            )),
            json!({ "reason": "no-provider" })
        );
        let settings = custom_settings("  ");
        assert_eq!(
            detail_of(&PostProcessFailure::new(&settings, FailureReason::NoModel)),
            json!({ "reason": "no-model", "providerId": "custom", "provider": "Custom" })
        );
    }

    #[test]
    fn an_unknown_reason_has_no_detail() {
        assert_eq!(PostProcessFailure::unknown().notice_detail(), None);
        assert_eq!(
            PostProcessFailure::unknown()
                .notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation),
            Notice::new(NoticeCode::PostProcessFailed, NoticeSource::Dictation)
        );
    }

    #[test]
    fn an_answer_that_is_no_text_is_named_for_the_frontend() {
        let failure = PostProcessFailure::new(
            &custom_settings("gemma4-12b-qat"),
            FailureReason::ImplausibleReply,
        );
        assert_eq!(
            FailureReason::ImplausibleReply.name(),
            Some("implausible-reply")
        );
        assert_eq!(
            detail_of(&failure),
            json!({
                "reason": "implausible-reply",
                "providerId": "custom",
                "provider": "Custom",
                "model": "gemma4-12b-qat"
            })
        );
    }

    #[test]
    fn a_failed_rework_says_so_in_its_detail_with_its_reason() {
        let failure =
            PostProcessFailure::new(&custom_settings("gemma4-12b-qat"), FailureReason::Timeout);
        let notice = failure.rework_notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
        assert_eq!(notice.code, NoticeCode::PostProcessFailed);
        let detail: Value =
            serde_json::from_str(notice.detail.as_deref().expect("a detail")).unwrap();
        let mut expected = detail_of(&failure);
        expected["rework"] = json!(true);
        assert_eq!(detail, expected);
        assert_eq!(detail["reason"], json!("timeout"));
        // A reason not known: the rework alone.
        let unknown = PostProcessFailure::unknown()
            .rework_notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
        assert_eq!(
            serde_json::from_str::<Value>(unknown.detail.as_deref().expect("a detail")).unwrap(),
            json!({ "rework": true })
        );
        // Any other notice has no such key.
        assert!(!failure
            .notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation)
            .detail
            .unwrap()
            .contains("rework"));
    }

    #[test]
    fn the_notice_carries_the_detail() {
        let failure = PostProcessFailure::new(
            &custom_settings("gemma4-12b-qat"),
            FailureReason::ModelNotFound,
        );
        let notice = failure.notice(NoticeCode::FilePostProcessFailed, NoticeSource::File);
        assert_eq!(notice.code, NoticeCode::FilePostProcessFailed);
        assert_eq!(notice.detail, failure.notice_detail());
        assert!(notice.detail.is_some());
    }
}

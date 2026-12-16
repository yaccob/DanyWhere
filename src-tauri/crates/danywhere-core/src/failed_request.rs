//! DanyWhere: where the request of a post-processing that gave no text
//! went, for History's line "Sent" (`src/components/settings/history/sent.ts`).
//!
//! A post-processing that succeeds keeps its request in its version's step
//! (`history_versions::AiStepDetails`). One that fails kept only its reason
//! (`dictation_record::DictationRecord::post_process_failure`), and the line
//! read the steps that succeeded only, so it said "Sent: nothing" for a
//! dictation whose text the provider had refused, or whose connection broke
//! on the way. [`FailedRequest`] keeps whether such a request reached
//! whoever was to get it: a DanyWhere or Sharplight server, the provider
//! this computer asked, or the provider the server handed it on to. It
//! keeps no content: no text, key, token or address, only the provider's
//! id, the model, the server's name as its operator set it and when.
//!
//! Whether a request reached them ([`Reached`]) follows from how it ended:
//! an answer of any kind (a refusal, an error status, an answer that was
//! empty or no text) came from whoever got it ([`Reached::Yes`]); a
//! connection that was never made, or a request never begun, sent nothing
//! ([`Reached::No`]); a request without an answer (a timeout, a connection
//! that broke, an error not known) may have reached them
//! ([`Reached::Maybe`]). A request asked twice (with the schema, then as one
//! message) reached them if either did ([`ReachLog`]).
//!
//! Entries from before this was kept have only the failure's reason;
//! [`FailedRequest::inferred`] reads from it what can be known.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::post_process_failure::FailureReason;

/// Whether a request reached whoever was to get it. Ordered: a request
/// asked twice reached them as far as the furthest of its tries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Reached {
    /// Nothing was sent: no request was begun, or no connection was made.
    No,
    /// It may have reached them: it went out and no answer came (a time
    /// limit, a connection that broke), or how it ended isn't known.
    Maybe,
    /// It reached them: they answered, if with a refusal or an error.
    Yes,
}

impl FailureReason {
    /// Whether a request that failed for this reason reached whoever was
    /// asked (the module's rule). [`FailureReason::ServerDidNotPostProcess`]
    /// can't tell by itself: a server without a session got nothing, one
    /// that refused the job got it; the app knows which
    /// (`post_process_place::ServerJobError`) and keeps that.
    pub fn reached(&self) -> Reached {
        match self {
            // Nothing was asked: the setup lacks a part, the profile is
            // gone, the model can't run here, or no connection was made.
            FailureReason::NotSetUp
            | FailureReason::NoProvider
            | FailureReason::NoModel
            | FailureReason::NoPrompt
            | FailureReason::NoSignIn
            | FailureReason::Unavailable
            | FailureReason::LocalModelMissing
            | FailureReason::ProfileGone
            | FailureReason::Unreachable => Reached::No,
            // An answer came: a refusal, a limit, an error status, an
            // answer without a usable text.
            FailureReason::NoApiKey
            | FailureReason::KeyRefused
            | FailureReason::NoCredit
            | FailureReason::FreeDailyLimit
            | FailureReason::KeyLimit
            | FailureReason::FreeBusy
            | FailureReason::PlanLimit
            | FailureReason::PlanNotEligible
            | FailureReason::RateLimited
            | FailureReason::ModelNotFound
            | FailureReason::Status(_)
            | FailureReason::EmptyReply
            | FailureReason::Truncated
            | FailureReason::ImplausibleReply
            | FailureReason::TooLongForLocalModel => Reached::Yes,
            // No answer, or one whose kind isn't known: an ended sign-in is
            // found before the request (its renewal) and after it (ChatGPT's
            // `subscription_sharing_invalid_user`); a raw error may be a
            // connection that broke.
            FailureReason::Timeout
            | FailureReason::SignInExpired
            | FailureReason::ServerDidNotPostProcess
            | FailureReason::Other(_)
            | FailureReason::Unknown => Reached::Maybe,
        }
    }
}

impl FailureReason {
    /// [`FailureReason::reached`] for a failure kept before requests were
    /// (`FailedRequest::inferred`). A missing key may have stopped the
    /// request before it went (the setup's check, `post_process_setup`,
    /// kept it as this reason too) or come back as a 401 to a request
    /// without one; the reason alone can't tell, so it may have gone.
    /// `server_was_set`: a server was set when the entry was made (its
    /// steps name one). A job the server got kept the reason its own try
    /// gave: a provider it couldn't reach, or a model of its own it
    /// couldn't start, reads as a connection this computer never made, so
    /// over a server it may have gone too.
    pub fn reached_as_kept_before(&self, server_was_set: bool) -> Reached {
        match self {
            FailureReason::NoApiKey => Reached::Maybe,
            FailureReason::Unreachable | FailureReason::LocalModelMissing if server_was_set => {
                Reached::Maybe
            }
            other => other.reached(),
        }
    }
}

/// The server that was to post-process: what reached it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ServerReached {
    /// Its name as its operator set it, as the app knew it then; `None`
    /// when no session had told it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub reached: Reached,
    /// The job carried the profile's API key, to hand on to the provider
    /// (`post_process_job::JobModel::Forwarded`): the key went as far as
    /// the job did.
    #[serde(default, skip_serializing_if = "is_false")]
    pub with_key: bool,
}

/// The provider that was to post-process: what reached it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProviderReached {
    /// The provider's id in the settings (`openai`, `local`, …).
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub reached: Reached,
    /// The server was to hand the request on to it; otherwise this
    /// computer asked it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub through_server: bool,
}

/// A post-processing's request that gave no text: whom it was for and
/// whether it reached them. Both `None`: nobody was to get it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FailedRequest {
    /// When it ended, in Unix seconds.
    pub at: i64,
    /// History ran it again for an entry; otherwise the dictation did.
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_history: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerReached>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderReached>,
    /// Read from a failure kept before this was (`Self::inferred`), not
    /// kept as it happened.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inferred: bool,
}

impl FailedRequest {
    /// A request for nobody yet; [`Self::to_server`] and
    /// [`Self::to_provider`] say whom.
    pub fn new(at: i64) -> Self {
        Self {
            at,
            from_history: false,
            server: None,
            provider: None,
            inferred: false,
        }
    }

    /// Whether any of it reached anybody, or may have.
    pub fn went_out(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|server| server.reached != Reached::No)
            || self
                .provider
                .as_ref()
                .is_some_and(|provider| provider.reached != Reached::No)
    }

    /// What a failure kept before this was says of its request: the
    /// notice's `detail` (`PostProcessFailure::notice_detail`; `"{}"` for a
    /// reason not known) of a post-processing that ended at `at`. Its
    /// provider by the detail's `providerId`, how far it got by its reason
    /// ([`FailureReason::reached_as_kept_before`], with `server_was_set`: a
    /// server was set when the entry was made); a reason this build doesn't
    /// know, or none, may have reached it. A server's part isn't in the
    /// detail: where the server didn't post-process, it may have got it.
    pub fn inferred(detail: &str, at: i64, server_was_set: bool) -> Self {
        let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(detail)
            .ok()
            .and_then(|value: serde_json::Value| value.as_object().cloned())
            .unwrap_or_default();
        let text = |name: &str| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let reason = text("reason")
            .as_deref()
            .and_then(FailureReason::named)
            .unwrap_or(FailureReason::Unknown);
        let reached = reason.reached_as_kept_before(server_was_set);
        let mut request = Self {
            inferred: true,
            ..Self::new(at)
        };
        if reason == FailureReason::ServerDidNotPostProcess {
            request.server = Some(ServerReached {
                name: None,
                reached,
                with_key: false,
            });
            return request;
        }
        request.provider = Some(ProviderReached {
            id: text("providerId").unwrap_or_default(),
            model: text("model"),
            reached,
            through_server: false,
        });
        request
    }
}

/// How far the tries of one post-processing got, while they run: a try
/// under way may have reached them; one that ended reached them as its
/// reason says. Whoever stops waiting (a time limit) reads it as it
/// stands.
#[derive(Debug, Default)]
pub struct ReachLog(Mutex<LogState>);

#[derive(Debug, Default, Clone, Copy)]
struct LogState {
    /// The furthest a try that ended got; `None`: none ended.
    ended: Option<Reached>,
    /// Tries under way.
    running: u32,
}

impl ReachLog {
    fn state(&self) -> std::sync::MutexGuard<'_, LogState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A try begins.
    pub fn begin(&self) {
        self.state().running += 1;
    }

    /// A try ended, having got as far as `reached`.
    pub fn end(&self, reached: Reached) {
        let mut state = self.state();
        state.running = state.running.saturating_sub(1);
        state.ended = Some(state.ended.map_or(reached, |ended| ended.max(reached)));
    }

    /// How far the tries got; `None`: none was begun.
    pub fn reached(&self) -> Option<Reached> {
        let state = *self.state();
        let running = (state.running > 0).then_some(Reached::Maybe);
        match (state.ended, running) {
            (None, None) => None,
            (Some(ended), None) => Some(ended),
            (None, Some(running)) => Some(running),
            (Some(ended), Some(running)) => Some(ended.max(running)),
        }
    }
}

/// For serde: a flag that is off is left out.
fn is_false(flag: &bool) -> bool {
    !*flag
}

#[cfg(test)]
mod tests;

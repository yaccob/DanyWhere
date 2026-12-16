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
            //
            // A model on this computer without memory: its helper may have
            // read the request before it failed, or ended while it loaded.
            FailureReason::Timeout
            | FailureReason::TooLittleMemory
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
    #[serde(skip_serializing_if = "is_false", default)]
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
    #[serde(skip_serializing_if = "is_false", default)]
    pub through_server: bool,
}

/// What a request kept in the entry's record carried, and what for
/// ([`FailedRequest::kind`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    /// A post-processing's request that gave no text.
    #[default]
    PostProcess,
    /// The dictation's recording, for its text, which no version's step
    /// keeps: History transcribed the entry again and got no text, or the
    /// app ended before the dictation's entry was made. Its server says
    /// where it went; without one, whether it left isn't known.
    Recording,
    /// The transcript, sent to the profile's provider to check the word
    /// lists' names (`word_list_check`), which no step keeps, whatever
    /// came of it.
    WordCheck,
}

/// A request whose outcome no version's step keeps: whom it was for and
/// whether it reached them. A post-processing's that gave no text, unless
/// [`Self::kind`] says otherwise. Both `None`: nobody was to get it.
/// Its `Debug` leaves [`Self::answer`]'s text out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FailedRequest {
    /// When it ended, in Unix seconds.
    pub at: i64,
    /// What it carried; a post-processing's request where it is left out,
    /// as in a record from before this was kept. An older build reads every
    /// kind as a post-processing's, and so still says that it went out.
    #[serde(skip_serializing_if = "is_post_process", default)]
    pub kind: RequestKind,
    /// History ran it again for an entry; otherwise the dictation did.
    #[serde(skip_serializing_if = "is_false", default)]
    pub from_history: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerReached>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderReached>,
    /// Read from a failure kept before this was (`Self::inferred`), not
    /// kept as it happened.
    #[serde(skip_serializing_if = "is_false", default)]
    pub inferred: bool,
    /// What came back where it couldn't be used without losing text (a
    /// list that doesn't fit the request, `llm_request::read_answer`): the
    /// text went in as it was, and History keeps this so nothing of the
    /// model's answer is lost either. The only content this record keeps;
    /// never in the log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

impl std::fmt::Debug for FailedRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FailedRequest")
            .field("at", &self.at)
            .field("kind", &self.kind)
            .field("from_history", &self.from_history)
            .field("server", &self.server)
            .field("provider", &self.provider)
            .field("inferred", &self.inferred)
            .field(
                "answer",
                &self.answer.as_ref().map(|answer| answer.chars().count()),
            )
            .finish()
    }
}

impl FailedRequest {
    /// A request for nobody yet; [`Self::to_server`] and
    /// [`Self::to_provider`] say whom.
    pub fn new(at: i64) -> Self {
        Self {
            at,
            kind: RequestKind::PostProcess,
            from_history: false,
            server: None,
            provider: None,
            inferred: false,
            answer: None,
        }
    }

    /// Whether any of it left this computer, or may have ([`Self::left`]):
    /// what History says of the entry and of the earlier dictations it took
    /// as context. Not what the entry keeps of its request: that asks
    /// [`Self::reached_anybody`].
    pub fn left_this_computer(&self) -> bool {
        self.left() != Reached::No
    }

    /// Whether anybody got it, or may have: the server, or a provider here
    /// or elsewhere, the local model included. What an entry keeps of what
    /// its request carried (context, selection, pieces) asks this, since a
    /// model read them wherever it ran; whether they left this computer
    /// asks [`Self::left_this_computer`].
    pub fn reached_anybody(&self) -> bool {
        let server = self.server.as_ref().map(|server| server.reached);
        let provider = self.provider.as_ref().map(|provider| provider.reached);
        server
            .into_iter()
            .chain(provider)
            .any(|reached| reached != Reached::No)
    }

    /// How far it got out of this computer: to the server, or to a
    /// provider elsewhere, as far as the furthest. A provider on this
    /// computer (DanyWhere's local model, Apple Intelligence) keeps what it
    /// got here, however far the request got to it.
    pub fn left(&self) -> Reached {
        let server = self.server.as_ref().map(|server| server.reached);
        let provider = self
            .provider
            .as_ref()
            .filter(|provider| !runs_on_this_computer(&provider.id))
            .map(|provider| provider.reached);
        server
            .into_iter()
            .chain(provider)
            .max()
            .unwrap_or(Reached::No)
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
/// Its `Debug` leaves the answer's text out.
#[derive(Default)]
pub struct ReachLog {
    state: Mutex<LogState>,
    /// What came back and couldn't be used ([`Self::answer_unusable`]).
    came_back: Mutex<Option<String>>,
}

impl std::fmt::Debug for ReachLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReachLog")
            .field("state", &*self.state())
            .field(
                "came_back",
                &self.came_back().map(|answer| answer.chars().count()),
            )
            .finish()
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct LogState {
    /// The furthest a try that ended got; `None`: none ended.
    ended: Option<Reached>,
    /// Tries under way.
    running: u32,
}

impl ReachLog {
    fn state(&self) -> std::sync::MutexGuard<'_, LogState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// An answer came that couldn't be used without losing text: History
    /// keeps it ([`FailedRequest::answer`]). The last one told counts.
    pub fn answer_unusable(&self, answer: &str) {
        *self
            .came_back
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(answer.to_string());
    }

    /// The answer told by [`Self::answer_unusable`], if one was.
    pub fn came_back(&self) -> Option<String> {
        self.came_back
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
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

/// Whether the provider `id` runs on this computer, so that nothing a
/// request gave it left: DanyWhere's local model and Apple Intelligence
/// (the window's `runsOnThisComputer`).
pub fn runs_on_this_computer(id: &str) -> bool {
    id == crate::settings::LOCAL_MODEL_PROVIDER_ID
        || id == crate::settings::APPLE_INTELLIGENCE_PROVIDER_ID
}

/// For serde: a post-processing's request, the kind of a record from
/// before kinds were kept, is left out.
fn is_post_process(kind: &RequestKind) -> bool {
    *kind == RequestKind::PostProcess
}

/// For serde: a flag that is off is left out.
fn is_false(flag: &bool) -> bool {
    !*flag
}

#[cfg(test)]
mod tests;

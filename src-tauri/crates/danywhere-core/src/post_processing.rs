//! DanyWhere: what a post-processing hands back to the dictation, as a value
//! of the core. The post-processing itself (`actions`) asks a provider.

use crate::post_process_failure::PostProcessFailure;

/// A transcription after post-processing (`actions::process_transcription`).
// `pub`, not `pub(crate)`: the public `dictation_flow::ports` traits return
// it, and the Linux CI's compiler refuses a crate-private type there (E0446).
pub struct ProcessedTranscription {
    pub final_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    /// DanyWhere: the name of that prompt, for History's versions
    /// (`history_versions`).
    pub post_process_prompt_name: Option<String>,
    /// DanyWhere: what else made `post_processed_text`, for History's ✨
    /// step: the prompts with their texts, the provider, its model, the
    /// instruction and the request word for word, as sent; the profile is
    /// the caller's to add (`AiStepDetails::in_profile`). Empty without a
    /// post-processed text.
    pub post_process_details: crate::history_versions::AiStepDetails,
    /// `final_text` is the bare transcript because post-processing failed;
    /// DanyWhere: why, for the notice (`post_process_failure`).
    pub post_process_failure: Option<PostProcessFailure>,
    /// DanyWhere: with a failure or [`Self::let_go`], whom its request was for and whether it
    /// reached them (`failed_request`), for History's line "Sent".
    pub post_process_sent: Option<crate::failed_request::FailedRequest>,
    /// DanyWhere: with a failure, the step as History shows it: what was
    /// sent, to whom, the error and how long it took (`failed_step`); the
    /// profile is the caller's to add (`FailedStep::in_profile`). `None`
    /// where the post-processing gave a text or wasn't asked for.
    pub post_process_failed_step: Option<crate::failed_step::FailedStep>,
    /// DanyWhere: the person asked for the text as it was recognized while
    /// the answer was waited for (`insert_now`): `final_text` is what was to
    /// be post-processed, no failure; `post_process_sent` says whom the
    /// request was for, as for one.
    pub let_go: bool,
    /// DanyWhere: the model that refused the profile's effort, so the text
    /// came at its default (`post_process_effort`).
    pub post_process_effort_refused_by: Option<String>,
    /// DanyWhere: a DanyWhere server was to post-process and didn't, and
    /// the profile's provider did it from this computer instead, as the
    /// setting `server_post_processing_fallback` allows
    /// (`post_process_place`): the text came, but not from where the user
    /// set it up.
    pub post_process_server_fallback: bool,
    /// DanyWhere: the earlier entries sent along as context
    /// (`dictation_context`).
    pub context_entry_ids: Vec<i64>,
    /// DanyWhere: what became of the context from earlier dictations: how
    /// many went along and from where, or why none did
    /// (`dictation_context::EntryContextOutcome`), for History's entry;
    /// `None` when no context was looked for.
    pub context_outcome: Option<crate::dictation_context::EntryContextOutcome>,
    /// DanyWhere: the collected context's pieces the request carried
    /// (`collected_context`), in their order; empty when none went along or
    /// no request left the computer with them.
    pub pieces_sent: Vec<crate::collected_context::ContextPiece>,
}

impl ProcessedTranscription {
    /// DanyWhere: the request of a post-processing that gave no text: whom
    /// it was for and how far it got (`failed_request`), the person's not
    /// waiting for it included; `None` where it gave a text or wasn't asked
    /// for.
    pub fn failed_request(&self) -> Option<&crate::failed_request::FailedRequest> {
        self.post_process_sent
            .as_ref()
            .filter(|_| self.let_go || self.post_process_failure.is_some())
    }

    /// DanyWhere: the request of a post-processing whose result isn't kept,
    /// a job cancelled after it ran, at `at`: [`Self::failed_request`], or
    /// for a text that came, whom its request reached (its step's provider
    /// and server). `None` where nothing was asked of anybody.
    pub fn request_not_kept(&self, at: i64) -> Option<crate::failed_request::FailedRequest> {
        use crate::failed_request::{FailedRequest, ProviderReached, Reached, ServerReached};
        use crate::history_versions::ServerPart;
        if let Some(failed) = self.failed_request() {
            return Some(failed.clone());
        }
        self.post_processed_text.as_ref()?;
        let details = &self.post_process_details;
        let server = details.server.as_ref().map(|server| ServerReached {
            name: server.name.clone(),
            reached: if server.sent {
                Reached::Yes
            } else {
                Reached::No
            },
            with_key: server.with_key,
        });
        let through_server = details
            .server
            .as_ref()
            .is_some_and(|server| server.part == ServerPart::Ran);
        let provider = details.provider.as_ref().map(|id| ProviderReached {
            id: id.clone(),
            model: details.model.clone(),
            reached: Reached::Yes,
            through_server,
        });
        Some(FailedRequest {
            server,
            provider,
            ..FailedRequest::new(at)
        })
    }
}

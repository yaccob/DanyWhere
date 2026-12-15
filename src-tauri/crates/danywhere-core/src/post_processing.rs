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
    /// DanyWhere: the selected text went along, and what for
    /// (`selected_text`); `None`: it didn't, or there was none.
    pub selection_sent: Option<crate::prompt_frame::SelectionUse>,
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

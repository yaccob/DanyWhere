//! DanyWhere: what a transcription hands back to the dictation, as a value of
//! the core. The engine (`managers::transcription`) makes it.

use crate::dictation_context::WordReplacement;
use crate::language_decision::LanguageDecision;

/// A finished transcription.
pub struct Transcription {
    pub text: String,
    /// The language it ran in and how that was chosen; `None` when there was
    /// no audio to run.
    pub language: Option<LanguageDecision>,
    /// DanyWhere: what the word list replaced in `text`
    /// (`dictation_context`).
    pub word_replacements: Vec<WordReplacement>,
    /// DanyWhere: the id of the speech model that made `text`; `None` when
    /// there was no audio to run.
    pub model_id: Option<String>,
    /// DanyWhere: whether that model took the word lists as vocabulary;
    /// false when there was no audio to run. Without it, words that resemble
    /// a list's term are candidates for `word_list_check`.
    pub takes_vocabulary: bool,
    /// DanyWhere: what a DanyWhere server had to do with `text`: whether it
    /// wrote it, or why this computer did, and whether the audio reached it
    /// (`history_versions::VersionStep::server`); `None` without a server
    /// set, and when there was no audio to run.
    pub server: Option<crate::history_versions::StepServer>,
}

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

impl Transcription {
    /// DanyWhere: no audio was run: no text, no language, no model.
    pub fn nothing() -> Self {
        Self {
            text: String::new(),
            language: None,
            word_replacements: Vec::new(),
            model_id: None,
            takes_vocabulary: false,
            server: None,
        }
    }

    /// DanyWhere: the runs of a recording cut into `parts` for its text
    /// pieces (`piece_cuts`) as one transcription: the text is what
    /// was spoken, the parts' texts joined with a space, as one dictation
    /// (History's transcript); the language and the model of the first run
    /// that names one, the word lists' replacements of all, whether every
    /// run took the word lists, and what a server had to do with any of
    /// them.
    pub fn of_parts(parts: &[crate::context_collection::SpokenPart], runs: Vec<Self>) -> Self {
        let text = crate::context_collection::spoken_text(parts);
        let takes_vocabulary = !runs.is_empty() && runs.iter().all(|run| run.takes_vocabulary);
        let mut language = None;
        let mut model_id = None;
        let mut word_replacements = Vec::new();
        let mut servers = Vec::new();
        for run in runs {
            language = language.or(run.language);
            model_id = model_id.or(run.model_id);
            word_replacements.extend(run.word_replacements);
            servers.push(run.server);
        }
        Self {
            text,
            language,
            word_replacements,
            model_id,
            takes_vocabulary,
            server: crate::history_versions::StepServer::of_runs(servers),
        }
    }
}

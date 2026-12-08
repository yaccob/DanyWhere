//! DanyWhere: what a transcription hands back to the dictation, as a value of
//! the core. The engine (`managers::transcription`) makes it.

use crate::dictation_context::WordReplacement;
use crate::language_decision::LanguageDecision;
use serde::{Deserialize, Serialize};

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
    /// DanyWhere: the speech model stopped before the end of the audio, so
    /// `text` is what it decoded up to there and may miss the rest; `None`
    /// when it decoded all of it.
    pub cut_short: Option<CutShort>,
    /// DanyWhere: what a DanyWhere server had to do with `text`: whether it
    /// wrote it, or why this computer did, and whether the audio reached it
    /// (`history_versions::VersionStep::server`); `None` without a server
    /// set, and when there was no audio to run.
    pub server: Option<crate::history_versions::StepServer>,
}

/// DanyWhere: why a speech model stopped decoding before the end of the
/// audio. The text up to there is kept either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutShort {
    /// Its output began repeating itself, and the engine stopped it; the
    /// text keeps one copy of what repeated.
    Repetition,
    /// It reached the most text it decodes for one run.
    Limit,
}

impl CutShort {
    /// The code a notice's detail carries (`NoticeCode::TranscriptCutShort`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Repetition => "repetition",
            Self::Limit => "limit",
        }
    }

    /// The reason that matters for several runs of one transcription (its
    /// chunks): a repetition over a limit, since its text dropped more.
    pub fn of_runs(runs: impl IntoIterator<Item = Option<Self>>) -> Option<Self> {
        runs.into_iter().flatten().max_by_key(|cut| match cut {
            Self::Limit => 0,
            Self::Repetition => 1,
        })
    }
}

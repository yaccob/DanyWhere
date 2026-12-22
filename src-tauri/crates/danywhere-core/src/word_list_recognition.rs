//! DanyWhere: whether the speech recognition of a dictation gets the word
//! lists while it recognizes (the user, 2026-12-22: a hint where it
//! doesn't, by what is known of each model on each way, not by a list of
//! names).
//!
//! What decides it is what the app hands the recognition, the same on
//! every way:
//! - on this computer, the model's architecture (`ModelInfo::
//!   supports_vocabulary`, `model_spec::vocabulary_by_architecture`): the
//!   words go into a run only for a model that reads as Whisper
//!   (`run_setup::vocabulary_for_model` and the helper's
//!   `recognition::helper::sharplight_info` in `danywhere-transcription`),
//!   so a file of an architecture the app doesn't know gets none either;
//! - on a Sharplight server, its map's `takes_prompt` for the model
//!   (`speech_model_map`, the built-in table where the server's file
//!   can't be read; a model whose entry lacks the field takes none): the
//!   field `prompt` goes along only then (`sharplight_client::piece`);
//!   unknown while the link has no map or the map doesn't name the model;
//! - a DanyWhere server never: its protocol gives a run its language only.
//!
//! Whether a list that goes along really changes what a model writes, only
//! a recording shows; nothing here asks one.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::DictationPlace;

/// Whether the recognition gets the word lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionGets {
    Yes,
    No,
    /// Nothing says: a Sharplight server whose map isn't known now or
    /// doesn't name the model.
    Unknown,
}

/// Who recognizes the dictation, as far as the word lists go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WordListRecognizer {
    ThisComputer,
    SharplightServer,
    DanywhereServer,
}

/// What the server in use says of the selected model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerFacts {
    /// A DanyWhere server (`ServerKind::Danywhere`).
    Danywhere,
    /// A Sharplight server: its map's `takes_prompt` for the model, `None`
    /// where the link has no map now or the map doesn't name the model.
    Sharplight { takes_prompt: Option<bool> },
}

/// What the page Word Lists says about the recognition of a dictation in
/// its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WordListRecognition {
    pub gets: RecognitionGets,
    pub by: WordListRecognizer,
    /// Whether the scope has words in its word lists that a dictation would
    /// hand on (`word_lists::merged_vocabulary`).
    pub has_words: bool,
}

impl WordListRecognition {
    /// Whether the hint shows: there are words, and the recognition
    /// doesn't get them. Not where it isn't known.
    pub fn warns(&self) -> bool {
        self.has_words && self.gets == RecognitionGets::No
    }
}

/// Whether the recognition of a dictation at `place` gets the word lists:
/// `here`, whether the selected model takes them on this computer
/// (`ModelInfo::supports_vocabulary`); `server`, what the server in use
/// says of it. `None` where nothing transcribes a dictation now (it waits
/// in History, or the model has no files and no server takes it).
pub fn of(
    place: Option<&DictationPlace>,
    here: bool,
    server: ServerFacts,
    has_words: bool,
) -> Option<WordListRecognition> {
    let yes_or_no = |takes: bool| {
        if takes {
            RecognitionGets::Yes
        } else {
            RecognitionGets::No
        }
    };
    let (gets, by) = match place? {
        DictationPlace::Local { .. } | DictationPlace::LocalServerDown { .. } => {
            (yes_or_no(here), WordListRecognizer::ThisComputer)
        }
        DictationPlace::DanywhereServer | DictationPlace::Server { .. } => match server {
            ServerFacts::Danywhere => (RecognitionGets::No, WordListRecognizer::DanywhereServer),
            ServerFacts::Sharplight { takes_prompt } => (
                takes_prompt.map_or(RecognitionGets::Unknown, yes_or_no),
                WordListRecognizer::SharplightServer,
            ),
        },
        DictationPlace::WaitsInHistory { .. }
        | DictationPlace::NoServerNoFiles { .. }
        | DictationPlace::NoServerDoesNotRunHere { .. }
        | DictationPlace::ServerDoesNotOfferNoFiles { .. } => return None,
    };
    Some(WordListRecognition {
        gets,
        by,
        has_words,
    })
}

#[cfg(test)]
mod tests;

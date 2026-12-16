//! DanyWhere: the text pieces as a dictation puts them in.
//!
//! A dictation takes the text pieces there are when its recording ends
//! ([`ContextCollection::text_pieces`]), makes its text of them and of what
//! was spoken ([`dictation_text`]) and, once it is over, tells the
//! collection how it ended ([`ContextCollection::dictation_over`]): the
//! pieces it took go once a result with them was inserted or copied, and
//! only those; after a cancel, an error or a post-processing without a
//! result they stay. Context pieces never go that way.

use super::{chars_of, CollectedPiece, CollectionError, ContextCollection, Removed};

/// A part of what was spoken, with the moment it began.
#[derive(Clone, PartialEq, Eq)]
pub struct SpokenPart {
    /// The part's text, as the transcription gave it.
    pub text: String,
    /// When it began (for the one part of a dictation: the recording's
    /// start), in milliseconds since the Unix epoch, as a piece's
    /// `taken_at_ms`.
    pub from_ms: i64,
}

/// Without the text.
impl std::fmt::Debug for SpokenPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpokenPart")
            .field("text_chars", &chars_of(&self.text))
            .field("from_ms", &self.from_ms)
            .finish()
    }
}

/// The text pieces a dictation took, in their order.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TextPieces {
    pieces: Vec<CollectedPiece>,
}

/// Without the texts.
impl std::fmt::Debug for TextPieces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.pieces.iter()).finish()
    }
}

impl TextPieces {
    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The pieces, in their order.
    pub fn pieces(&self) -> &[CollectedPiece] {
        &self.pieces
    }

    /// The dictation's text of these pieces and `spoken` ([`dictation_text`]).
    pub fn text_with(&self, spoken: &[SpokenPart]) -> String {
        dictation_text(&self.pieces, spoken)
    }
}

/// How a dictation that took text pieces ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A result with the pieces is in the application.
    Inserted,
    /// A result with the pieces is on the clipboard.
    Copied,
    /// The person cancelled it, at whatever step.
    Cancelled,
    /// It failed, at whatever step: no text, nothing inserted.
    Failed,
    /// Post-processing gave no result, whatever went in instead.
    PostProcessingWithoutResult,
}

/// The text of a dictation: `pieces` (text pieces, in their collection's
/// order) and the parts of what was spoken, in the order of the time of
/// collecting.
pub fn dictation_text(pieces: &[CollectedPiece], spoken: &[SpokenPart]) -> String {
    let _ = pieces; // STUB: what was spoken alone, as before
    spoken
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl ContextCollection {
    /// The text pieces there are now, in their order: what a dictation
    /// takes when its recording ends.
    pub fn text_pieces(&self) -> TextPieces {
        TextPieces::default() // STUB
    }

    /// Tells the collection how a dictation that took `taken` ended.
    pub fn dictation_over(
        &self,
        taken: &TextPieces,
        outcome: Outcome,
    ) -> Result<Removed, CollectionError> {
        let _ = (taken, outcome); // STUB
        let state = self.lock();
        Ok(super::nothing(&state))
    }
}

#[cfg(test)]
mod tests;

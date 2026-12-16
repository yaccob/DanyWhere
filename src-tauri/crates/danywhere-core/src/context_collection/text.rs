//! DanyWhere: the text pieces as a dictation puts them in.
//!
//! A dictation takes the text pieces there are when its recording ends
//! ([`ContextCollection::text_pieces`]), makes its text of them and of what
//! was spoken ([`dictation_text`]) and, once it is over, tells the
//! collection how it ended ([`ContextCollection::dictation_over`]): the
//! pieces it took go once a result with them was inserted or copied, and
//! only those; after a cancel, an error or a post-processing without a
//! result they stay. Context pieces never go that way.

use super::{
    chars_of, nothing, refuse_if_blocked, tallies_of, CollectedPiece, CollectionError,
    ContextCollection, Removed, Role,
};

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
    /// These pieces, in this order.
    pub fn of(pieces: Vec<CollectedPiece>) -> Self {
        Self { pieces }
    }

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

    /// The parts of the dictation's text of these pieces and `spoken`
    /// ([`dictation_parts`]); none without pieces, where what was spoken
    /// goes as the one text it always was.
    pub fn parts_with(&self, spoken: &[SpokenPart]) -> Vec<TextPart> {
        if self.pieces.is_empty() {
            return Vec::new();
        }
        dictation_parts(&self.pieces, spoken)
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
    /// A result with the pieces waits in History, for "Insert Last
    /// Dictation" or "Paste Last Transcript": they are part of it.
    Kept,
}

/// What stands between two parts of a dictation's text.
pub const BETWEEN_PARTS: &str = "\n\n";

/// What a part of a dictation's text is.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PartKind {
    /// What was spoken.
    Spoken,
    /// A text piece, with the name of the application it came from where
    /// that is known.
    Piece {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
    },
}

/// One part of a dictation's text ([`dictation_parts`]): what was spoken
/// or a text piece, as it goes in, white space at its ends gone.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextPart {
    #[serde(flatten)]
    pub kind: PartKind,
    pub text: String,
}

/// Without the text.
impl std::fmt::Debug for TextPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextPart")
            .field("spoken", &matches!(self.kind, PartKind::Spoken))
            .field("text_chars", &chars_of(&self.text))
            .finish()
    }
}

impl TextPart {
    /// The part as a request to a language model carries it
    /// (`llm_request::Part`): spoken, or selected with its application.
    pub fn for_request(&self) -> crate::llm_request::Part<'_> {
        crate::llm_request::Part {
            kind: match &self.kind {
                PartKind::Spoken => crate::llm_request::PartKind::Spoken,
                PartKind::Piece { app } => crate::llm_request::PartKind::Selected {
                    app: app.as_deref(),
                },
            },
            text: &self.text,
        }
    }
}

/// The parts of a dictation's text: `pieces` (text pieces, in their
/// collection's order) and the parts of what was spoken (in their order,
/// each with the moment it began), in the order of the time of collecting.
/// A piece collected before the first part began comes before it, one
/// collected while a part was spoken after it and before the next part;
/// pieces in the same span keep the collection's order, which the person
/// may have changed. Each part is one of its own, also beside another of
/// the same kind; white space at the ends of each goes, inside it stays,
/// and a part left empty is left out.
pub fn dictation_parts(pieces: &[CollectedPiece], spoken: &[SpokenPart]) -> Vec<TextPart> {
    // The span a piece falls into: 0 before the first part, i after the
    // i-th part began.
    let span_of = |piece: &CollectedPiece| {
        spoken
            .iter()
            .take_while(|part| part.from_ms <= piece.taken_at_ms)
            .count()
    };
    let mut parts: Vec<TextPart> = Vec::with_capacity(pieces.len() + spoken.len());
    for span in 0..=spoken.len() {
        if span > 0 {
            parts.push(TextPart {
                kind: PartKind::Spoken,
                text: spoken[span - 1].text.clone(),
            });
        }
        parts.extend(
            pieces
                .iter()
                .filter(|piece| span_of(piece) == span)
                .map(|piece| TextPart {
                    kind: PartKind::Piece {
                        app: piece.app_name.clone(),
                    },
                    text: piece.text.clone(),
                }),
        );
    }
    parts
        .into_iter()
        .map(|part| TextPart {
            text: part.text.trim().to_string(),
            ..part
        })
        .filter(|part| !part.text.is_empty())
        .collect()
}

/// `parts` as one text: what stands between two of them is
/// [`BETWEEN_PARTS`].
pub fn join_parts(parts: &[TextPart]) -> String {
    parts
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join(BETWEEN_PARTS)
}

/// The text of a dictation: its parts ([`dictation_parts`]) joined
/// ([`join_parts`]). Without pieces, one spoken part comes out exactly as
/// it came.
pub fn dictation_text(pieces: &[CollectedPiece], spoken: &[SpokenPart]) -> String {
    if pieces.is_empty() {
        if let [part] = spoken {
            return part.text.clone();
        }
    }
    join_parts(&dictation_parts(pieces, spoken))
}

impl Outcome {
    /// Whether a result with the pieces went in, so that they are used up.
    pub fn uses_up(self) -> bool {
        matches!(self, Self::Inserted | Self::Copied | Self::Kept)
    }
}

impl ContextCollection {
    /// The text pieces there are now, in their order: what a dictation
    /// takes when its recording ends.
    pub fn text_pieces(&self) -> TextPieces {
        TextPieces {
            pieces: self
                .lock()
                .pieces
                .iter()
                .filter(|piece| piece.role == Role::Text)
                .cloned()
                .collect(),
        }
    }

    /// Tells the collection how a dictation that took `taken` ended: their
    /// reservation ends either way ([`ContextCollection::take_at_end`]);
    /// where a result with them went in ([`Outcome::uses_up`]), the pieces
    /// it took go, those that are still text pieces; one collected
    /// meanwhile, moved to the context or removed stays as it is.
    /// Otherwise nothing changes, and another dictation may take them.
    /// What went is what to tell the person.
    ///
    /// Pieces whose result went in go from this run also where the file
    /// can't be written (a full disk, a file that couldn't be read): the
    /// next dictation would put them in a second time. The error says
    /// that the file still holds them, for the next start.
    pub fn dictation_over(
        &self,
        taken: &TextPieces,
        outcome: Outcome,
    ) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        for piece in &taken.pieces {
            state.reserved.remove(&piece.id);
        }
        let used = |piece: &CollectedPiece| {
            piece.role == Role::Text && taken.pieces.iter().any(|took| took.id == piece.id)
        };
        if !outcome.uses_up() || !state.pieces.iter().any(used) {
            return Ok(nothing(&state));
        }
        let before = std::mem::take(&mut state.pieces);
        let (removed, kept): (Vec<_>, Vec<_>) = before.into_iter().partition(used);
        state.pieces = kept;
        refuse_if_blocked(&state)?;
        self.store(&state)?;
        Ok(Removed::Pieces {
            removed: removed.iter().map(CollectedPiece::summary).collect(),
            left: tallies_of(&state.pieces),
        })
    }
}

impl ContextCollection {
    /// Uses up the text pieces with the ids `ids` once a text with them went
    /// in later: History's entry of a dictation that gave its pieces back
    /// (its insertion failed, it was cancelled after its entry was kept),
    /// put in with "Paste Last Transcript", copied or inserted by the
    /// service. Only those still text pieces and not reserved by a dictation
    /// under way go; what went is what to tell the person. As
    /// [`ContextCollection::dictation_over`], they go from this run also
    /// where the file can't be written.
    pub fn use_up(&self, ids: &[String]) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        let gone: Vec<String> = state
            .pieces
            .iter()
            .filter(|piece| {
                piece.role == Role::Text
                    && ids.contains(&piece.id)
                    && !state.reserved.contains(&piece.id)
            })
            .map(|piece| piece.id.clone())
            .collect();
        if gone.is_empty() {
            return Ok(nothing(&state));
        }
        let before = std::mem::take(&mut state.pieces);
        let (removed, kept): (Vec<_>, Vec<_>) = before
            .into_iter()
            .partition(|piece| gone.contains(&piece.id));
        state.pieces = kept;
        refuse_if_blocked(&state)?;
        self.store(&state)?;
        Ok(Removed::Pieces {
            removed: removed.iter().map(CollectedPiece::summary).collect(),
            left: tallies_of(&state.pieces),
        })
    }
}

#[cfg(test)]
mod tests;

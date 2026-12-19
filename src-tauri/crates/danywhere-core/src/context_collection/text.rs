//! DanyWhere: the text pieces as a dictation puts them in.
//!
//! A dictation takes the text pieces there are when its recording ends
//! ([`ContextCollection::text_pieces`]), makes its text of them and of what
//! was spoken ([`dictation_text`]) and, once it is over, tells the
//! collection how it ended ([`ContextCollection::dictation_over`]): the
//! pieces it took stay, as disabled, once a result with them was
//! inserted, copied or kept (`super::disabled`); after a cancel, an error or a
//! post-processing without a result they stay new. Context pieces are
//! never marked.

use super::{chars_of, CollectedPiece, ContextCollection, Role};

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
    /// Whether they are the text worked on last, which a spoken
    /// instruction alone takes along ([`PartKind::LastText`]).
    last_text: bool,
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
        Self {
            pieces,
            last_text: false,
        }
    }

    /// These pieces as the text worked on last, which a spoken instruction
    /// alone takes along: their parts are [`PartKind::LastText`].
    pub fn as_last_text(self) -> Self {
        Self {
            last_text: true,
            ..self
        }
    }

    /// Whether they go as the text worked on last ([`Self::as_last_text`]).
    pub fn are_last_text(&self) -> bool {
        self.last_text
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The pieces, in their order.
    pub fn pieces(&self) -> &[CollectedPiece] {
        &self.pieces
    }

    /// How many pieces, with how many characters.
    pub fn tally(&self) -> super::Tally {
        super::tally_of(&self.pieces)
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
        let parts = dictation_parts(&self.pieces, spoken);
        if self.last_text {
            as_last_text(parts)
        } else {
            parts
        }
    }
}

/// `parts` with each text piece as one worked on last
/// ([`PartKind::LastText`]).
pub fn as_last_text(parts: Vec<TextPart>) -> Vec<TextPart> {
    parts
        .into_iter()
        .map(|part| match part.kind {
            PartKind::Piece { app } => TextPart {
                kind: PartKind::LastText { app },
                text: part.text,
            },
            _ => part,
        })
        .collect()
}

/// What was spoken in `parts`, as one transcript: each part's text without
/// white space at its ends, empty ones left out, joined with a space. What
/// History keeps of a dictation whose recording was cut for its text
/// pieces, and where its pieces stand in it
/// (`history_entry::EntryTextPiece::text_place`).
pub fn spoken_text(parts: &[SpokenPart]) -> String {
    parts
        .iter()
        .map(|part| part.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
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

/// What stands between two parts of a dictation's text, unless a short
/// piece stands in the middle of a sentence ([`join_parts`]).
pub const BETWEEN_PARTS: &str = "\n\n";

/// What stands around a short piece in the middle of a sentence
/// ([`join_parts`]).
pub const IN_A_SENTENCE: &str = " ";

/// The longest piece, in characters, that [`join_parts`] puts into a
/// sentence; a longer one is a passage of its own.
pub const SHORT_PIECE_CHARS: usize = 200;

/// What a part of a dictation's text is.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PartKind {
    /// What was spoken (between two cuts of the recording).
    Spoken,
    /// A text piece, with the application it came from.
    Piece { app: Option<String> },
    /// A text piece the person worked on last, disabled after its use by
    /// the exit's text rule, which a spoken instruction alone takes along
    /// again (`AfterUse::of`, `TextPieces::as_last_text`): it goes as the section
    /// `last_text` (`llm_request::names::LAST_TEXT`), which the command
    /// uses only where it needs an existing text. A job that carries one
    /// requires a server that knows it (`server_protocol::LAST_TEXT`).
    LastText { app: Option<String> },
}

/// One part of a dictation's text, its white space at both ends gone.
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
            .field("kind", &self.kind)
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
                PartKind::Piece { app } | PartKind::LastText { app } => {
                    crate::llm_request::PartKind::Selected {
                        app: app.as_deref(),
                    }
                }
            },
            text: &self.text,
        }
    }

    /// Whether it is a text piece worked on last ([`PartKind::LastText`]).
    pub fn is_last_text(&self) -> bool {
        matches!(self.kind, PartKind::LastText { .. })
    }

    /// This part as a text piece of the dictation's text: a piece worked on
    /// last becomes an ordinary one, for whoever doesn't know the
    /// difference (`server_protocol::LAST_TEXT`).
    pub fn as_piece(self) -> Self {
        match self.kind {
            PartKind::LastText { app } => Self {
                kind: PartKind::Piece { app },
                text: self.text,
            },
            _ => self,
        }
    }
}

/// The parts of a dictation: `pieces` (text pieces, in their collection's
/// order) and the parts of what was spoken (in their order, each with the
/// moment it began), in the order of the time of collecting. A piece
/// collected before or in the moment the first part began comes before
/// it, one collected while a part was spoken after it and before the next
/// part: a part after a cut begins at the press of the piece that cut the
/// recording there (`piece_cuts`). Pieces in the same span keep the
/// collection's order, which the person may have changed. White space at
/// the ends of each part goes, inside it stays, and a part left empty is
/// left out.
pub fn dictation_parts(pieces: &[CollectedPiece], spoken: &[SpokenPart]) -> Vec<TextPart> {
    // The span a piece falls into: 0 before the first part, i after the
    // i-th part began.
    let span_of = |piece: &CollectedPiece| {
        spoken
            .iter()
            .take_while(|part| part.from_ms < piece.taken_at_ms)
            .count()
    };
    let mut parts: Vec<TextPart> = Vec::with_capacity(pieces.len() + spoken.len());
    for span in 0..=spoken.len() {
        if span > 0 {
            parts.push(TextPart {
                kind: PartKind::Spoken,
                text: spoken[span - 1].text.trim().to_string(),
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
                    text: piece.text.trim().to_string(),
                }),
        );
    }
    parts.retain(|part| !part.text.is_empty());
    parts
}

/// The text of a dictation: its parts ([`dictation_parts`]) joined
/// ([`join_parts`]). Without pieces, one spoken part comes out exactly as it
/// came.
pub fn dictation_text(pieces: &[CollectedPiece], spoken: &[SpokenPart]) -> String {
    if pieces.is_empty() {
        if let [part] = spoken {
            return part.text.clone();
        }
    }
    join_parts(&dictation_parts(pieces, spoken))
}

/// Whether `text` ends a sentence or a clause that stands by itself: a
/// closing mark at its end, of Latin, CJK, Arabic, Devanagari, Ethiopic or
/// Armenian script, also behind closing quotes and brackets (German ones
/// close with “ and ‘). An ellipsis
/// ("…" or "...") doesn't: speech models write it where a recording or a
/// thought breaks off, which a part cut for a piece does. Spanish "¡" and
/// "¿" open a sentence and don't close one.
pub fn ends_a_sentence(text: &str) -> bool {
    const CLOSING_MARKS: &[char] = &[
        '.', '!', '?', ':', ';', '。', '！', '？', '：', '；', '．', '｡', '؟', '۔', '।', '॥', '።',
        '፧', '՝', '։', '‼', '⁇', '⁈', '⁉',
    ];
    const CLOSING_QUOTES: &[char] = &[
        '"', '\'', '”', '’', '“', '‘', '»', '«', '›', ')', ']', '}', '」', '』', '）', '】', '〕',
        '》', '〉', '*', '_',
    ];
    let end = text.trim_end().trim_end_matches(CLOSING_QUOTES);
    !end.ends_with("...") && !end.ends_with('…') && end.ends_with(CLOSING_MARKS)
}

/// Whether `piece` may stand inside a sentence: short and on one line.
fn fits_in_a_sentence(piece: &str) -> bool {
    !piece.contains(['\n', '\r']) && piece.chars().count() <= SHORT_PIECE_CHARS
}

/// The text of `parts`, in their order, each trimmed and empty ones left
/// out: between two parts an empty line ([`BETWEEN_PARTS`]), except where
/// a short piece on one line ([`SHORT_PIECE_CHARS`]) follows what was
/// spoken without a closing mark at its end ([`ends_a_sentence`]; an
/// ellipsis leaves it open): it
/// stands in that sentence, with a space on both sides
/// ([`IN_A_SENTENCE`]), and so does a short piece right behind it. Two
/// spoken parts with nothing between them (a piece left out) are one
/// sentence, a space between them. The rule is the same with and without
/// post-processing, and for the parts a language model gives back.
pub fn join_parts(parts: &[TextPart]) -> String {
    let texts: Vec<&str> = parts.iter().map(|part| part.text.as_str()).collect();
    joined(&texts, &separators(parts))
}

/// `texts`, one for each of `like` (a language model's entries for the
/// parts that went out), joined by what [`join_parts`] puts between those
/// parts, so that an entry the model ended otherwise than its part
/// doesn't break a sentence apart or run two together. An empty text is
/// left out with its part.
pub fn join_as(texts: &[&str], like: &[TextPart]) -> String {
    let (kept, parts): (Vec<&str>, Vec<TextPart>) = texts
        .iter()
        .zip(like)
        .filter(|(text, _)| !text.trim().is_empty())
        .map(|(text, part)| (*text, part.clone()))
        .unzip();
    joined(&kept, &separators(&parts))
}

/// `texts`, each trimmed, with `separators` before them; one without a
/// separator is left out.
fn joined(texts: &[&str], separators: &[Option<&'static str>]) -> String {
    let mut text = String::new();
    for (part, separator) in texts.iter().zip(separators) {
        if let Some(separator) = separator {
            text.push_str(separator);
            text.push_str(part.trim());
        }
    }
    text
}

/// What stands before each of `parts` in [`join_parts`]: nothing before
/// the first, `None` for a part left out (empty).
fn separators(parts: &[TextPart]) -> Vec<Option<&'static str>> {
    // Whether the part before ended inside a sentence.
    let mut open = false;
    let mut first = true;
    parts
        .iter()
        .map(|part| {
            let part_text = part.text.trim();
            if part_text.is_empty() {
                return None;
            }
            let (separator, inside) = match &part.kind {
                PartKind::Piece { .. } | PartKind::LastText { .. }
                    if open && fits_in_a_sentence(part_text) =>
                {
                    (IN_A_SENTENCE, true)
                }
                PartKind::Piece { .. } | PartKind::LastText { .. } => (BETWEEN_PARTS, false),
                PartKind::Spoken if open => (IN_A_SENTENCE, true),
                PartKind::Spoken => (BETWEEN_PARTS, false),
            };
            let separator = if first { "" } else { separator };
            first = false;
            open = match &part.kind {
                PartKind::Spoken => !ends_a_sentence(part_text),
                // A piece in a sentence leaves it open; a passage ends it.
                PartKind::Piece { .. } | PartKind::LastText { .. } => inside,
            };
            Some(separator)
        })
        .collect()
}

impl Outcome {
    /// Whether a result with the pieces went in, so that the exit's rule
    /// applies to them: disabled out of the box
    /// ([`ContextCollection::dictation_over_after`]).
    pub fn disables(self) -> bool {
        matches!(self, Self::Inserted | Self::Copied | Self::Kept)
    }
}

impl ContextCollection {
    /// The text pieces a dictation that ended now would take, in their
    /// order: those not disabled.
    pub fn text_pieces(&self) -> TextPieces {
        TextPieces::of(
            self.lock()
                .pieces
                .iter()
                .filter(|piece| piece.role == Role::Text && !piece.disabled)
                .cloned()
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests;

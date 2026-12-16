//! DanyWhere: a History entry as History hands it out, and what it keeps
//! of a selection. Moved out of `managers::history` and `selected_text` so
//! that the core's events (`events::HistoryChange`) can carry an entry.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::language_decision::{LanguageDecision, LanguageSource};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct HistoryEntry {
    pub id: i64,
    pub file_name: String,
    pub timestamp: i64,
    pub saved: bool,
    pub title: String,
    pub transcription_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    pub post_process_requested: bool,
    /// DanyWhere: whether the dictation, or the file's transcription,
    /// itself asked for post-processing, kept once History's wand, a
    /// transcription again or the redo changed `post_process_requested`
    /// (which then says whether the entry counts as post-processed); `None`
    /// while nothing changed it, or where it was changed before this was
    /// kept: then `post_process_requested` is all there is to go by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_post_process_requested: Option<bool>,
    /// The name of the file this entry was transcribed from; `None` for a
    /// dictation.
    pub source_name: Option<String>,
    /// The language it was transcribed in, when known.
    pub language: Option<String>,
    /// How that language was chosen; `None` before it was recorded.
    pub language_source: Option<LanguageSource>,
    /// DanyWhere: the id of the speech model of its latest transcription;
    /// `None` before it was recorded, or when no model ran. Each version
    /// keeps the model that made it (`VersionStep::model`).
    pub transcription_model: Option<String>,
    /// The storage limit deleted the recording; the transcript stays, but
    /// there is nothing to play or transcribe again.
    pub recording_removed: bool,
    /// DanyWhere: it has no recording (`recording_removed` holds too)
    /// because its recording couldn't be saved and checked when it was
    /// dictated, not because of the storage limit (review of 2026-12-05,
    /// finding 24).
    #[serde(default)]
    pub recording_not_saved: bool,
    /// DanyWhere: the entry's versions, a stack of texts: at least one, the
    /// entry's result last (`history_versions`).
    pub versions: Vec<crate::history_versions::HistoryVersion>,
    /// DanyWhere: the window it was dictated in and its context for
    /// post-processing (`dictation_context`).
    pub window_context: crate::dictation_context::EntryWindowContext,
    /// DanyWhere: the instruction spoken for this dictation's
    /// post-processing (the instruction shortcut), as heard; `None` when it
    /// had none, empty when nothing was heard. It belongs to the entry, not
    /// to its text: it is searched, but never copied, pasted or sent along
    /// as context (`dictation_context`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoken_instruction: Option<String>,
    /// DanyWhere: the file in the recordings folder that holds the
    /// instruction's audio, for playing it and transcribing it again; `None`
    /// without one, or once the storage limit removed it with the recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoken_instruction_file: Option<String>,
    /// DanyWhere: the text selected when it was dictated, when it went
    /// along to post-processing (`selected_text`); `None` without one. Like
    /// the spoken instruction it belongs to the entry: never searched,
    /// copied or pasted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<EntrySelection>,
    /// DanyWhere: what it keeps of its dictation's making and delivery
    /// (`dictation_record`): its profile, its end, why its post-processing
    /// failed, and how and where its text went; `None` for an entry from
    /// before, or a file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictation: Option<crate::dictation_record::DictationRecord>,
    /// DanyWhere: every server that got the entry's recording, each once,
    /// as History kept it when a change of the stack would have taken the
    /// step that said so (`sent_recording::RecordingServer`): it belongs to
    /// the recording, whatever becomes of the versions. Empty for an entry
    /// whose stack never changed, whose steps still say it.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub recording_servers: Vec<crate::sent_recording::RecordingServer>,
    /// DanyWhere: the parts its dictation's text was made of, where it had
    /// text pieces: what was spoken and each piece, in the dictation's
    /// order, each with where it came from (`EntryTextPieces::shown_parts`).
    /// Empty without text pieces. History's database keeps the pieces;
    /// reading a page of entries fills this.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub text_parts: Vec<EntryPart>,
}

/// DanyWhere: a part of an entry's text as History shows it: what was
/// spoken, or a text piece with the application it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EntryPart {
    /// It was spoken; else a text piece.
    pub spoken: bool,
    /// The application a text piece came from, where that is known.
    pub app: Option<String>,
    /// Its text, as it went in.
    pub text: String,
}

/// A selection as History keeps it with its entry, when it went along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EntrySelection {
    /// The text as sent, at most [`CHAR_LIMIT`] characters.
    pub text: String,
    /// Its length in characters before it was cut.
    pub chars: u32,
    pub truncated: bool,
    /// The application it was selected in.
    pub app_name: Option<String>,
    /// When it left the computer (Unix seconds); `None` while it hasn't.
    pub sent_at: Option<i64>,
}

/// DanyWhere: an instruction spoken for a dictation's post-processing, as
/// the dictation hands it to History
/// (`managers::history::HistoryManager::save_entry_with_instruction`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpokenInstruction {
    /// What was heard; empty when nothing was.
    pub text: String,
    /// Its audio (16 kHz mono, as a recording's); empty: none is kept.
    pub samples: Vec<f32>,
}

/// DanyWhere: what a transcription ran with, as History keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TranscribedWith {
    /// The language it ran in and how that was chosen.
    pub language: Option<LanguageDecision>,
    /// The id of the speech model that ran; `None` when none did.
    pub model: Option<String>,
    /// What a DanyWhere server had to do with it
    /// (`history_versions::VersionStep::server`); `None` without a server
    /// set.
    pub server: Option<crate::history_versions::StepServer>,
}

/// DanyWhere: one text piece an entry's dictation put in with what was
/// spoken (`context_collection::text`), as History keeps it: its text, the
/// application it came from, its id in the collection and when its key was
/// pressed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EntryTextPiece {
    pub text: String,
    pub app: Option<String>,
    /// When its key was pressed, in milliseconds since the Unix epoch.
    pub taken_at_ms: i64,
    /// Its id in the collection (`CollectedPiece::id`), so that putting the
    /// entry's text in later uses it up there too; `None` for a piece kept
    /// without one.
    pub piece_id: Option<String>,
    /// Where in the entry's recording its key was pressed: the number of
    /// samples the recording kept by then, which leave out the pauses its
    /// voice activity detection left out (`piece_cuts`); `None` for a
    /// piece added before the recording began. "Transcribe Again" cuts the
    /// recording there as the dictation did.
    pub recording_place: Option<i64>,
}

/// Without the text.
impl std::fmt::Debug for EntryTextPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryTextPiece")
            .field("text_chars", &self.text.chars().count())
            .field("app", &self.app)
            .field("taken_at_ms", &self.taken_at_ms)
            .field("piece_id", &self.piece_id)
            .field("recording_place", &self.recording_place)
            .finish()
    }
}

/// DanyWhere: an entry's text pieces, part of its input beside the
/// transcript, with the moment its recording began: what post-processing
/// it again, transcribing it again or redoing it for another application's
/// profile puts in with what was spoken, in the order the dictation had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryTextPieces {
    pub pieces: Vec<EntryTextPiece>,
    /// When the entry's recording began, in milliseconds since the Unix
    /// epoch.
    pub spoken_from_ms: i64,
    /// What was spoken in the parts the dictation cut its recording into
    /// for the pieces (`dictation_flow::spoken_parts`), where it cut it;
    /// empty for a recording heard as one.
    pub spoken_parts: Vec<crate::context_collection::SpokenPart>,
}

impl EntryTextPieces {
    /// The text pieces a dictation took, its recording begun at
    /// `spoken_from_ms`, each at its place in the recording (`places`, in
    /// the same order; `piece_cuts::PiecePlace`).
    pub fn of(
        taken: &crate::context_collection::TextPieces,
        spoken_from_ms: i64,
        places: &[crate::piece_cuts::PiecePlace],
    ) -> Self {
        Self {
            spoken_parts: Vec::new(),
            pieces: taken
                .pieces()
                .iter()
                .enumerate()
                .map(|(index, piece)| EntryTextPiece {
                    text: piece.text.clone(),
                    app: piece.app_name.clone(),
                    taken_at_ms: piece.taken_at_ms,
                    piece_id: Some(piece.id.clone()),
                    recording_place: places
                        .get(index)
                        .and_then(|place| place.place)
                        .and_then(|place| i64::try_from(place).ok()),
                })
                .collect(),
            spoken_from_ms,
        }
    }

    /// Where each piece lies in the entry's recording, for cutting it as
    /// its dictation did (`piece_cuts::plan`). A piece collected during
    /// the recording that has no place (kept by a build before places)
    /// goes behind what was spoken.
    pub fn places(&self, samples: usize) -> Vec<crate::piece_cuts::PiecePlace> {
        self.pieces
            .iter()
            .map(|piece| crate::piece_cuts::PiecePlace {
                taken_at_ms: piece.taken_at_ms,
                place: match piece.recording_place {
                    Some(place) => Some(usize::try_from(place).unwrap_or(0)),
                    None if piece.taken_at_ms < self.spoken_from_ms => None,
                    None => Some(samples),
                },
            })
            .collect()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The ids its pieces had in the collection.
    pub fn piece_ids(&self) -> Vec<String> {
        self.pieces
            .iter()
            .filter_map(|piece| piece.piece_id.clone())
            .collect()
    }

    /// Whether a transcription again of the entry, whose transcript was
    /// `before`, that heard `heard` stops for want of speech: where nothing
    /// was heard, as without pieces, unless the entry had no words either
    /// (an instruction alone on these pieces), which its pieces carry; a
    /// transcript is never replaced by nothing.
    pub fn heard_nothing_stops(&self, heard: &str, before: &str) -> bool {
        heard.trim().is_empty() && (self.is_empty() || !before.trim().is_empty())
    }

    /// The entry's text with `spoken` as what was spoken: the dictation's
    /// order of pieces and speech (`context_collection::dictation_text`),
    /// in the parts its dictation cut the recording into where `spoken` is
    /// still what they make ([`spoken`](Self::spoken)), else as one part, a
    /// piece pressed before anything was heard before it, any other
    /// collected during the recording behind it; without pieces, `spoken`
    /// exactly.
    pub fn text_with(&self, spoken: &str) -> String {
        self.text_with_parts(&self.spoken(spoken))
    }

    /// The entry's text with what was spoken in `parts`, the parts its
    /// recording was cut into for the pieces (`piece_cuts::plan` with
    /// [`places`](Self::places)), each piece where its dictation had it.
    pub fn text_with_parts(&self, parts: &[crate::context_collection::SpokenPart]) -> String {
        crate::context_collection::dictation_text(&self.collected(), parts)
    }

    /// The parts of [`EntryTextPieces::text_with`], each by itself, for a
    /// request to a language model (`context_collection::dictation_parts`);
    /// none without pieces.
    pub fn parts_with(&self, spoken: &str) -> Vec<crate::context_collection::TextPart> {
        self.parts_of(&self.spoken(spoken))
    }

    /// The parts of [`EntryTextPieces::text_with_parts`], each by itself;
    /// none without pieces.
    pub fn parts_of(
        &self,
        spoken: &[crate::context_collection::SpokenPart],
    ) -> Vec<crate::context_collection::TextPart> {
        if self.is_empty() {
            return Vec::new();
        }
        crate::context_collection::dictation_parts(&self.collected(), spoken)
    }

    /// The parts of the entry's text with `spoken` as what was spoken, as
    /// History shows them ([`HistoryEntry::text_parts`]); none without
    /// pieces.
    pub fn shown_parts(&self, spoken: &str) -> Vec<EntryPart> {
        self.parts_with(spoken)
            .into_iter()
            .map(|part| match part.kind {
                crate::context_collection::PartKind::Spoken => EntryPart {
                    spoken: true,
                    app: None,
                    text: part.text,
                },
                crate::context_collection::PartKind::Piece { app } => EntryPart {
                    spoken: false,
                    app,
                    text: part.text,
                },
            })
            .collect()
    }

    /// What was spoken, `spoken`, in its parts: those the dictation cut
    /// the recording into ([`spoken_parts`](Self::spoken_parts)) while
    /// `spoken` is still their texts joined as the transcript joins them
    /// (`Transcription::of_parts`); else one part, begun where the first
    /// part of the recording's cut begins.
    pub fn spoken(&self, spoken: &str) -> Vec<crate::context_collection::SpokenPart> {
        if self.spoken_parts.len() > 1
            && crate::transcription_result::joined_spoken(&self.spoken_parts) == spoken.trim()
        {
            return self.spoken_parts.clone();
        }
        let from_ms = crate::piece_cuts::plan(&[], self.spoken_from_ms, &self.places(usize::MAX))
            .first()
            .map_or(self.spoken_from_ms, |part| part.from_ms);
        vec![crate::context_collection::SpokenPart {
            text: spoken.to_string(),
            from_ms,
        }]
    }

    /// These pieces with `parts`, what was spoken in the parts its
    /// recording was cut into, kept where there are several.
    pub fn with_spoken_parts(mut self, parts: &[crate::context_collection::SpokenPart]) -> Self {
        self.spoken_parts = if parts.len() > 1 {
            parts.to_vec()
        } else {
            Vec::new()
        };
        self
    }

    /// The pieces as the collection held them.
    fn collected(&self) -> Vec<crate::context_collection::CollectedPiece> {
        self.pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| crate::context_collection::CollectedPiece {
                id: index.to_string(),
                text: piece.text.clone(),
                app_name: piece.app.clone(),
                app_id: None,
                window_title: None,
                taken_at_ms: piece.taken_at_ms,
                role: crate::context_collection::Role::Text,
                other: serde_json::Map::new(),
            })
            .collect()
    }
}

#[cfg(test)]
mod text_piece_tests {
    use super::*;

    fn one_piece() -> EntryTextPieces {
        EntryTextPieces {
            spoken_parts: Vec::new(),
            pieces: vec![EntryTextPiece {
                text: "Der Vertrag läuft bis März.".to_string(),
                ..Default::default()
            }],
            spoken_from_ms: 1_000,
        }
    }

    #[test]
    fn a_transcription_again_that_hears_nothing_never_replaces_what_was_spoken() {
        // With a piece and "hallo", a model that hears nothing stops.
        assert!(one_piece().heard_nothing_stops("", "hallo"));
        assert!(one_piece().heard_nothing_stops("  ", "hallo"));
        // Without pieces, as before.
        assert!(EntryTextPieces::default().heard_nothing_stops("", "hallo"));
        assert!(EntryTextPieces::default().heard_nothing_stops("", ""));
        // An instruction alone on its pieces had no words: it goes on.
        assert!(!one_piece().heard_nothing_stops("", ""));
        // Something heard goes on.
        assert!(!one_piece().heard_nothing_stops("neu", "hallo"));
    }

    #[test]
    fn a_piece_keeps_its_id_and_where_in_the_recording_its_key_was_pressed() {
        let pieces: Vec<crate::context_collection::CollectedPiece> =
            [("a", 500), ("b", 1_000), ("c", 1_750)]
                .into_iter()
                .map(|(id, at)| crate::context_collection::CollectedPiece {
                    id: id.to_string(),
                    text: format!("Stück {id}"),
                    app_name: None,
                    app_id: None,
                    window_title: None,
                    taken_at_ms: at,
                    role: crate::context_collection::Role::Text,
                    other: serde_json::Map::new(),
                })
                .collect();
        // "b" was pressed in the moment the recording began, before anything
        // was kept; "c" after 16 000 kept samples, whatever time passed.
        let places = [None, Some(0), Some(16_000)].map(|place| crate::piece_cuts::PiecePlace {
            taken_at_ms: 0,
            place,
        });
        let kept = EntryTextPieces::of(
            &crate::context_collection::TextPieces::of(pieces),
            1_000,
            &places,
        );
        let places: Vec<(Option<String>, Option<i64>)> = kept
            .pieces
            .iter()
            .map(|piece| (piece.piece_id.clone(), piece.recording_place))
            .collect();
        assert_eq!(
            places,
            vec![
                (Some("a".to_string()), None),
                (Some("b".to_string()), Some(0)),
                (Some("c".to_string()), Some(16_000)),
            ]
        );
        // What "Transcribe Again" cuts with.
        let again: Vec<Option<usize>> = kept.places(48_000).iter().map(|p| p.place).collect();
        assert_eq!(again, vec![None, Some(0), Some(16_000)]);
        assert_eq!(kept.piece_ids(), ["a", "b", "c"]);
    }

    fn placed(text: &str, taken_at_ms: i64, recording_place: Option<i64>) -> EntryTextPiece {
        EntryTextPiece {
            text: text.to_string(),
            taken_at_ms,
            recording_place,
            ..Default::default()
        }
    }

    #[test]
    fn a_piece_kept_without_a_place_goes_before_or_behind_by_its_press() {
        let kept = EntryTextPieces {
            spoken_parts: Vec::new(),
            pieces: vec![placed("vorher", 500, None), placed("während", 2_000, None)],
            spoken_from_ms: 1_000,
        };
        let places: Vec<Option<usize>> = kept.places(48_000).iter().map(|p| p.place).collect();
        assert_eq!(places, vec![None, Some(48_000)]);
    }

    #[test]
    fn as_one_part_a_piece_pressed_before_anything_was_heard_stays_before_it() {
        let kept = EntryTextPieces {
            spoken_parts: Vec::new(),
            pieces: vec![
                placed("Liebe Frau Okafor", 1_400, Some(0)),
                placed("Grüße", 9_000, Some(64_000)),
            ],
            spoken_from_ms: 1_000,
        };
        assert_eq!(
            kept.text_with("danke für den Bericht."),
            "Liebe Frau Okafor\n\ndanke für den Bericht.\n\nGrüße"
        );
    }

    #[test]
    fn in_its_parts_each_piece_stands_where_its_dictation_had_it() {
        let kept = EntryTextPieces {
            spoken_parts: Vec::new(),
            pieces: vec![placed("den Vertrag", 4_000, Some(48_000))],
            spoken_from_ms: 1_000,
        };
        let parts =
            [("Ich schicke dir", 1_000), ("morgen zurück.", 4_000)].map(|(text, from_ms)| {
                crate::context_collection::SpokenPart {
                    text: text.to_string(),
                    from_ms,
                }
            });
        assert_eq!(
            kept.text_with_parts(&parts),
            "Ich schicke dir den Vertrag morgen zurück."
        );
    }
}

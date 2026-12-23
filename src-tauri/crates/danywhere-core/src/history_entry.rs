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
    /// DanyWhere: the column of `recording_servers` holds something this
    /// build can't read (a later build's), so it doesn't know which servers
    /// got the recording, and History says so instead of "nothing". What
    /// stands there is kept.
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub recording_servers_unreadable: bool,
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
/// (`managers::history::HistoryManager::save_new_entry`).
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

/// DanyWhere: what a finished dictation's entry is made of
/// ([`of_dictation`]).
#[derive(Clone, Debug, Default)]
pub struct NewDictation {
    /// Its recording's file.
    pub file_name: String,
    pub transcription_text: String,
    pub post_process_requested: bool,
    /// What its own post-processing came back with, its prompt's name
    /// included.
    pub post_processed: Option<crate::history_versions::PostProcessed>,
    pub made_with: TranscribedWith,
    /// Its spoken instruction as heard, also as nothing; `None`: dictated
    /// without one.
    pub spoken_instruction: Option<String>,
    /// What it keeps of its making (`dictation_record`).
    pub record: Option<crate::dictation_record::DictationRecord>,
}

/// DanyWhere: a new entry with all History keeps beside it, which it stores
/// in one write (`HistoryManager::save_new_entry`).
#[derive(Clone, Copy)]
pub struct NewEntry<'a> {
    /// The entry but for its number and its title, with its window and its
    /// context ([`HistoryEntry::window_context`]).
    pub entry: &'a HistoryEntry,
    /// The audio of its spoken instruction; empty without any.
    pub instruction_audio: &'a [f32],
    /// The collected context's pieces that went along with it.
    pub pieces: &'a [crate::collected_context::ContextPiece],
    /// The text pieces that went in with what was spoken.
    pub text_pieces: Option<&'a EntryTextPieces>,
    /// Asked once, when nothing is waited for any more and the entry is
    /// about to be written: adds what came to be known meanwhile, or says
    /// that it is no longer to be saved (`false`).
    pub ready: &'a dyn Fn(&mut HistoryEntry) -> bool,
}

impl<'a> NewEntry<'a> {
    /// `entry` with nothing beside it.
    pub fn alone(entry: &'a HistoryEntry) -> Self {
        Self {
            entry,
            instruction_audio: &[],
            pieces: &[],
            text_pieces: None,
            ready: &|_| true,
        }
    }
}

/// DanyWhere: the entry of `dictation`, finished at `timestamp` (Unix
/// seconds), as reading it back from History gives it, but for its number
/// and its title, which it gets when it is saved, and the audio of its
/// spoken instruction, whose file is written then
/// (`HistoryManager::save_new_entry`).
pub fn of_dictation(dictation: NewDictation, timestamp: i64) -> HistoryEntry {
    let NewDictation {
        file_name,
        transcription_text,
        post_process_requested,
        post_processed,
        made_with,
        spoken_instruction,
        record,
    } = dictation;
    let spoken_instruction = spoken_instruction.map(|text| text.trim().to_string());
    let (language, language_source) = match made_with.language {
        Some(decision) => (decision.language, Some(decision.source)),
        None => (None, None),
    };
    let (post_processed_text, post_process_prompt, prompt_name, details) = match post_processed {
        Some(processed) => (
            Some(processed.text),
            processed.prompt,
            processed.prompt_name,
            processed.details,
        ),
        None => (None, None, None, Default::default()),
    };
    // DanyWhere: as reading it back gives it (`history_versions`), with
    // the prompt's name on its ✨ step.
    let mut versions = crate::history_versions::versions_of_new_entry(
        &transcription_text,
        post_processed_text.as_deref(),
        Some(timestamp.saturating_mul(1000)),
        made_with.model.as_deref(),
    );
    crate::history_versions::name_the_prompt(&mut versions, prompt_name.as_deref());
    // DanyWhere: what a DanyWhere server had to do with the
    // transcription, where one was set.
    crate::history_versions::note_the_server(&mut versions, made_with.server.as_ref());
    // DanyWhere: and what else made it (user, 2026-11-29).
    crate::history_versions::describe_ai_steps(&mut versions, &details);
    // DanyWhere: its ✨ step ran with the instruction; one heard as
    // nothing went to no model.
    if spoken_instruction
        .as_deref()
        .is_some_and(|text| !text.is_empty())
    {
        crate::history_versions::mark_spoken_instruction(&mut versions);
    }
    HistoryEntry {
        text_parts: Vec::new(),
        id: 0,
        file_name,
        timestamp,
        saved: false,
        title: String::new(),
        transcription_text,
        post_processed_text,
        post_process_prompt,
        post_process_requested,
        own_post_process_requested: None,
        source_name: None,
        language,
        language_source,
        transcription_model: made_with.model,
        recording_removed: false,
        recording_not_saved: false,
        versions,
        window_context: Default::default(),
        spoken_instruction,
        spoken_instruction_file: None,
        selection: None,
        dictation: record.filter(|record| !record.is_empty()),
        recording_servers: Vec::new(),
        recording_servers_unreadable: false,
    }
}

/// DanyWhere: one text piece an entry's dictation put in with what was
/// spoken (`context_collection::text`), as History keeps it: its text, the
/// application it came from, its id in the collection and when its key was
/// pressed.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryTextPiece {
    pub text: String,
    pub app: Option<String>,
    /// When its key was pressed, in milliseconds since the Unix epoch.
    pub taken_at_ms: i64,
    /// Its id in the collection (`CollectedPiece::id`), so that putting the
    /// entry's text in later uses it up there too; `None` for a piece kept
    /// without one.
    pub piece_id: Option<String>,
    /// Where in the entry's recording it stands: the cut its dictation made
    /// there (`piece_cuts::settle`), counted in the samples the recording
    /// kept, which leave out the pauses its voice activity detection left
    /// out; 0 before what was spoken, the recording's length behind it;
    /// `None` for a piece added before the recording began. "Transcribe
    /// Again" cuts the recording there as the dictation did
    /// (`piece_cuts::parts_at`).
    pub recording_place: Option<i64>,
    /// Where in the entry's transcript it stands, in characters: the end
    /// of what was spoken before it (0 before all of it, the transcript's
    /// length behind it), so that whatever puts the entry's text in later,
    /// without hearing it again, puts it where its dictation did
    /// ([`EntryTextPieces::spoken_parts`]); `None` for a piece added before
    /// the recording began, and where it isn't known.
    pub text_place: Option<i64>,
    /// The checksum of the transcript `text_place` counts in
    /// ([`transcript_checksum`]): a transcript changed since (by hand, a
    /// version deleted, one heard again) has the piece as without a place.
    pub text_checksum: Option<i64>,
}

/// The checksum a piece's `text_place` keeps of its transcript: FNV-1a over
/// its UTF-8, the same in every build.
pub fn transcript_checksum(transcript: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in transcript.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    i64::from_ne_bytes(hash.to_ne_bytes())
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
            .field("text_place", &self.text_place)
            .field("text_checksum", &self.text_checksum)
            .finish()
    }
}

/// DanyWhere: an entry's text pieces, part of its input beside the
/// transcript, with the moment its recording began: what post-processing
/// it again, transcribing it again or redoing it for another application's
/// profile puts in with what was spoken, in the order the dictation had.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryTextPieces {
    pub pieces: Vec<EntryTextPiece>,
    /// When the entry's recording began, in milliseconds since the Unix
    /// epoch.
    pub spoken_from_ms: i64,
    /// Whether they went as the text worked on last, with a spoken
    /// instruction alone (`TextPieces::as_last_text`): doing the entry again
    /// sends them so again. An entry kept before this was known reads as
    /// not.
    pub last_text: bool,
    /// What becomes of them once the entry's text goes in later ("Paste
    /// Last Transcript", "Copy Last Transcript", the service): the text
    /// rule of the exit its dictation took (`workflow::PieceRule::after`).
    /// `None`: an entry kept before this was known, which reads as
    /// disabled, as the factory has it ([`Self::after_use`]).
    pub after: Option<crate::workflow::After>,
}

impl EntryTextPieces {
    /// The text pieces a dictation took, its recording begun at
    /// `spoken_from_ms`, each at its cut in the recording (`places`, in the
    /// same order; `piece_cuts::PiecePlace`) and at its place in
    /// `transcript`, what was spoken in the parts `spoken` ([`placed`]).
    ///
    /// [`placed`]: Self::placed
    pub fn of(
        taken: &crate::context_collection::TextPieces,
        spoken_from_ms: i64,
        places: &[crate::piece_cuts::PiecePlace],
        spoken: &[crate::context_collection::SpokenPart],
        transcript: &str,
    ) -> Self {
        Self {
            pieces: taken
                .pieces()
                .iter()
                .map(|piece| EntryTextPiece {
                    text: piece.text.clone(),
                    app: piece.app_name.clone(),
                    taken_at_ms: piece.taken_at_ms,
                    piece_id: Some(piece.id.clone()),
                    recording_place: None,
                    text_place: None,
                    text_checksum: None,
                })
                .collect(),
            spoken_from_ms,
            last_text: taken.are_last_text(),
            after: None,
        }
        .placed(places, spoken, transcript)
    }

    /// These pieces with `after`, what becomes of them once the entry's
    /// text goes in later.
    pub fn with_after(self, after: crate::workflow::After) -> Self {
        Self {
            after: Some(after),
            ..self
        }
    }

    /// What becomes of them once the entry's text goes in later: the rule
    /// kept with them, else the factory's (`After::Disabled`).
    pub fn after_use(&self) -> crate::workflow::After {
        self.after
            .clone()
            .unwrap_or(crate::workflow::After::Disabled)
    }

    /// These pieces at `places` in the recording (in their order), and in
    /// `transcript`, what was spoken in the parts `spoken`
    /// (`context_collection::spoken_text` of them, as the dictation, "Transcribe
    /// Again" and the redo keep it): each where the dictation's text has it
    /// (`context_collection::dictation_parts`), behind the spoken parts that
    /// began before its press. A transcript that isn't those parts leaves
    /// the place in it unknown.
    pub fn placed(
        mut self,
        places: &[crate::piece_cuts::PiecePlace],
        spoken: &[crate::context_collection::SpokenPart],
        transcript: &str,
    ) -> Self {
        for (index, piece) in self.pieces.iter_mut().enumerate() {
            let place = places.get(index).and_then(|place| place.place);
            piece.recording_place = place.and_then(|place| i64::try_from(place).ok());
            piece.text_place = place.and_then(|_| {
                let span = spoken
                    .iter()
                    .take_while(|part| part.from_ms < piece.taken_at_ms)
                    .count();
                let chars = if span >= spoken.len() {
                    transcript.chars().count()
                } else {
                    let before = crate::context_collection::spoken_text(&spoken[..span]);
                    if !transcript.starts_with(&before) {
                        return None;
                    }
                    before.chars().count()
                };
                i64::try_from(chars).ok()
            });
            piece.text_checksum = piece.text_place.map(|_| transcript_checksum(transcript));
        }
        self
    }

    /// Where each piece stands in the entry's recording of `samples`
    /// samples, for cutting it as its dictation did (`piece_cuts::parts_at`).
    /// A piece collected during the recording that has no place goes behind
    /// what was spoken.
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

    /// What was spoken in `transcript`, the entry's, in the parts its
    /// pieces stand between, each with the moment it counts as begun: the
    /// parts its dictation had (`text_place`), for what puts the entry's
    /// text in without hearing it again ("Insert Last Dictation", "Copy
    /// Last", post-processing it again, the redo for another profile) and
    /// for a request that names each part. A piece without a place in it,
    /// or with one kept for another transcript (`text_checksum`: corrected
    /// by hand, a version deleted), stands before what was spoken where it
    /// did in the recording, else behind it.
    pub fn spoken_parts(&self, transcript: &str) -> Vec<crate::context_collection::SpokenPart> {
        let chars: Vec<char> = transcript.chars().collect();
        let checksum = transcript_checksum(transcript);
        let places: Vec<crate::piece_cuts::PiecePlace> = self
            .pieces
            .iter()
            .map(|piece| crate::piece_cuts::PiecePlace {
                taken_at_ms: piece.taken_at_ms,
                place: match (
                    piece
                        .text_place
                        .filter(|_| piece.text_checksum == Some(checksum)),
                    piece.recording_place,
                ) {
                    (Some(place), _) => Some(usize::try_from(place).unwrap_or(0)),
                    (None, Some(0)) => Some(0),
                    (None, _) if piece.taken_at_ms < self.spoken_from_ms => None,
                    (None, _) => Some(chars.len()),
                },
            })
            .collect();
        crate::piece_cuts::parts_at(chars.len(), self.spoken_from_ms, &places)
            .into_iter()
            .map(|part| crate::context_collection::SpokenPart {
                text: chars[part.samples]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string(),
                from_ms: part.from_ms,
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

    /// The entry's text with `transcript`, its transcript: each piece where
    /// its dictation had it ([`spoken_parts`](Self::spoken_parts)); without
    /// pieces, `transcript` exactly.
    pub fn text_with(&self, transcript: &str) -> String {
        if self.pieces.is_empty() {
            return transcript.to_string();
        }
        self.text_with_parts(&self.spoken_parts(transcript))
    }

    /// The parts of the entry's text with `transcript`, its transcript, in
    /// their order ([`spoken_parts`](Self::spoken_parts),
    /// `context_collection::dictation_parts`), each by itself for a request
    /// to a language model; none without pieces, where the transcript goes
    /// as the one text it always was.
    pub fn parts_with(&self, transcript: &str) -> Vec<crate::context_collection::TextPart> {
        if self.is_empty() {
            return Vec::new();
        }
        self.parts_of(&self.spoken_parts(transcript))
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
        let parts = crate::context_collection::dictation_parts(&self.collected(), spoken);
        if self.last_text {
            crate::context_collection::as_last_text(parts)
        } else {
            parts
        }
    }

    /// The parts of the entry's text with `transcript`, its transcript, as
    /// History shows them ([`HistoryEntry::text_parts`]); none without
    /// pieces.
    pub fn shown_parts(&self, transcript: &str) -> Vec<EntryPart> {
        self.parts_with(transcript)
            .into_iter()
            .map(|part| match part.kind {
                crate::context_collection::PartKind::Spoken => EntryPart {
                    spoken: true,
                    app: None,
                    text: part.text,
                },
                crate::context_collection::PartKind::Piece { app }
                | crate::context_collection::PartKind::LastText { app } => EntryPart {
                    spoken: false,
                    app,
                    text: part.text,
                },
            })
            .collect()
    }

    /// The entry's text with what was spoken in `parts`, the parts its
    /// recording was cut into for the pieces (`piece_cuts::parts_at` with
    /// [`places`](Self::places)), each piece where its dictation had it.
    pub fn text_with_parts(&self, parts: &[crate::context_collection::SpokenPart]) -> String {
        crate::context_collection::dictation_text(&self.collected(), parts)
    }

    /// The pieces as the collection's, for the order of the dictation's
    /// text.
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
                disabled: false,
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
            pieces: vec![EntryTextPiece {
                text: "Der Vertrag läuft bis März.".to_string(),
                ..Default::default()
            }],
            spoken_from_ms: 1_000,
            last_text: false,
            after: None,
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
                    disabled: false,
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
            &[crate::context_collection::SpokenPart {
                text: "hallo".to_string(),
                from_ms: 1_000,
            }],
            "hallo",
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

    fn part(text: &str, from_ms: i64) -> crate::context_collection::SpokenPart {
        crate::context_collection::SpokenPart {
            text: text.to_string(),
            from_ms,
        }
    }

    fn collected(text: &str, taken_at_ms: i64) -> crate::context_collection::CollectedPiece {
        crate::context_collection::CollectedPiece {
            id: format!("{taken_at_ms}"),
            text: text.to_string(),
            app_name: None,
            app_id: None,
            window_title: None,
            taken_at_ms,
            role: crate::context_collection::Role::Text,
            disabled: false,
            other: serde_json::Map::new(),
        }
    }

    /// A dictation cut twice: "Ich schicke dir", a piece, "den Brief", two
    /// pieces in a row, "morgen zurück.", and one piece before and one
    /// behind all of it.
    fn cut_twice() -> (EntryTextPieces, String) {
        let spoken = [
            part("Ich schicke dir", 1_000),
            part("den Brief", 4_000),
            part("morgen zurück.", 7_100),
        ];
        let transcript = crate::context_collection::spoken_text(&spoken);
        let pieces = [
            collected("Vorweg", 500),
            collected("den Vertrag", 4_000),
            collected("und", 7_000),
            collected("das Angebot", 7_100),
            collected("Grüße", 9_000),
        ];
        let places = [None, Some(30_000), Some(70_000), Some(70_000), Some(96_000)].map(|place| {
            crate::piece_cuts::PiecePlace {
                taken_at_ms: 0,
                place,
            }
        });
        let kept = EntryTextPieces::of(
            &crate::context_collection::TextPieces::of(pieces.to_vec()),
            1_000,
            &places,
            &spoken,
            &transcript,
        );
        (kept, transcript)
    }

    #[test]
    fn without_hearing_it_again_each_piece_stands_where_its_dictation_had_it() {
        let (kept, transcript) = cut_twice();
        assert_eq!(transcript, "Ich schicke dir den Brief morgen zurück.");
        let text_places: Vec<Option<i64>> = kept.pieces.iter().map(|p| p.text_place).collect();
        assert_eq!(text_places, [None, Some(15), Some(25), Some(25), Some(40)]);
        let dictated = crate::context_collection::dictation_text(
            &[
                collected("Vorweg", 500),
                collected("den Vertrag", 4_000),
                collected("und", 7_000),
                collected("das Angebot", 7_100),
                collected("Grüße", 9_000),
            ],
            &[
                part("Ich schicke dir", 1_000),
                part("den Brief", 4_000),
                part("morgen zurück.", 7_100),
            ],
        );
        assert_eq!(kept.text_with(&transcript), dictated);
        assert_eq!(
            kept.text_with(&transcript),
            "Vorweg\n\nIch schicke dir den Vertrag den Brief und das Angebot morgen zurück.\n\nGrüße"
        );
        let spoken: Vec<String> = kept
            .spoken_parts(&transcript)
            .into_iter()
            .map(|part| part.text)
            .collect();
        assert_eq!(spoken, ["Ich schicke dir", "den Brief", "morgen zurück."]);
        assert_eq!(kept.parts_with(&transcript).len(), 8);
    }

    #[test]
    fn a_transcript_changed_after_the_places_were_kept_has_the_pieces_behind_it() {
        let (kept, transcript) = cut_twice();
        // Corrected by hand in place: the places belong to the old text.
        let corrected = format!("Hallo, {transcript}");
        assert_eq!(
            kept.text_with(&corrected),
            "Vorweg\n\nHallo, Ich schicke dir den Brief morgen zurück.\n\nden Vertrag\n\nund\n\ndas \
             Angebot\n\nGrüße"
        );
        let spoken: Vec<String> = kept
            .spoken_parts(&corrected)
            .into_iter()
            .map(|part| part.text)
            .collect();
        assert_eq!(spoken, std::slice::from_ref(&corrected));
        // Its own transcript still has them where they were spoken.
        assert_eq!(
            kept.text_with(&transcript),
            "Vorweg\n\nIch schicke dir den Vertrag den Brief und das Angebot morgen zurück.\n\nGrüße"
        );
    }

    #[test]
    fn places_kept_for_a_newer_transcript_don_t_cut_an_older_one() {
        // "Transcribe Again" kept the places in its transcript; that
        // version deleted, the older transcript counts again.
        let (kept, _) = cut_twice();
        let older = "Ich schick dir den Brief morgen zurück.";
        assert_eq!(
            kept.text_with(older),
            "Vorweg\n\nIch schick dir den Brief morgen zurück.\n\nden Vertrag\n\nund\n\ndas \
             Angebot\n\nGrüße"
        );
        // The places in the recording stay for hearing it again.
        let places: Vec<Option<i64>> = kept.pieces.iter().map(|p| p.recording_place).collect();
        assert_eq!(places[1], Some(30_000));
    }

    #[test]
    fn a_transcript_the_parts_dont_make_leaves_the_place_in_it_unknown() {
        let spoken = [part("Ich schicke dir", 1_000), part("morgen.", 4_000)];
        let kept = EntryTextPieces::of(
            &crate::context_collection::TextPieces::of(vec![collected("X", 4_000)]),
            1_000,
            &[crate::piece_cuts::PiecePlace {
                taken_at_ms: 4_000,
                place: Some(30_000),
            }],
            &spoken,
            "Ganz etwas anderes.",
        );
        assert_eq!(kept.pieces[0].text_place, None);
        // Then behind it, as before places were kept.
        assert_eq!(
            kept.text_with("Ganz etwas anderes."),
            "Ganz etwas anderes.\n\nX"
        );
    }

    #[test]
    fn a_piece_kept_without_a_place_goes_before_or_behind_by_its_press() {
        let kept = EntryTextPieces {
            pieces: vec![placed("vorher", 500, None), placed("während", 2_000, None)],
            spoken_from_ms: 1_000,
            last_text: false,
            after: None,
        };
        let places: Vec<Option<usize>> = kept.places(48_000).iter().map(|p| p.place).collect();
        assert_eq!(places, vec![None, Some(48_000)]);
    }

    #[test]
    fn as_one_part_a_piece_pressed_before_anything_was_heard_stays_before_it() {
        let kept = EntryTextPieces {
            pieces: vec![
                placed("Liebe Frau Okafor", 1_400, Some(0)),
                placed("Grüße", 9_000, Some(64_000)),
            ],
            spoken_from_ms: 1_000,
            last_text: false,
            after: None,
        };
        assert_eq!(
            kept.text_with("danke für den Bericht."),
            "Liebe Frau Okafor\n\ndanke für den Bericht.\n\nGrüße"
        );
    }

    #[test]
    fn in_its_parts_each_piece_stands_where_its_dictation_had_it() {
        let kept = EntryTextPieces {
            pieces: vec![placed("den Vertrag", 4_000, Some(48_000))],
            spoken_from_ms: 1_000,
            last_text: false,
            after: None,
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

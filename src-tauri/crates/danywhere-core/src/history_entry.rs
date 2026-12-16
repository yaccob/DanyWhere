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

//! DanyWhere: History as the background jobs need it: the ports through
//! which `danywhere-transcription`'s jobs (a file, or an entry transcribed
//! or post-processed again) read an entry with its audio and store what
//! came of it. The storage adapter implements them on its
//! `HistoryManager`; tests put [`testing::FakeJobHistory`] in its place.

use crate::collected_context::ContextPiece;
use crate::dictation_context::{EntryContextOutcome, WordReplacement};
use crate::failed_request::FailedRequest;
use crate::failed_step::FailedStep;
use crate::history_entry::{EntryTextPieces, HistoryEntry};
use crate::history_versions::{
    NewTranscription, PostProcessTarget, PostProcessed, StoredPostProcessing,
};
use crate::server_dictation::ServerNeeded;
use anyhow::Result;

/// The audio History keeps of an entry, as 16 kHz mono samples.
pub trait EntryAudio {
    /// `entry`'s recording; an error where it was removed or can't be read.
    fn recording_samples(&self, entry: &HistoryEntry) -> Result<Vec<f32>>;
    /// The audio of a spoken instruction, kept as `file` beside the
    /// recordings ([`HistoryEntry::spoken_instruction_file`]).
    fn instruction_samples(&self, file: &str) -> Result<Vec<f32>>;
}

/// History as the background jobs work on it. Each method does one thing;
/// what is stored, and when, the jobs decide. Whoever shows the entries
/// hears of each change from the implementation. The jobs call it from
/// threads outside the async runtime ([`crate::runtime::block_on`]).
pub trait JobHistory: EntryAudio + Send + Sync {
    /// The entry `id`; `None` when it is gone.
    fn entry(&self, id: i64) -> Result<Option<HistoryEntry>>;
    /// A file's `samples` as a new recording and its entry, named after the
    /// file `source_name` and without a text yet. The recording is there
    /// whole before its entry; where either fails, neither stays.
    fn add_file(&self, samples: Vec<f32>, source_name: String) -> Result<HistoryEntry>;
    /// The text pieces the entry's dictation put in with what was spoken;
    /// none when it had none or they can't be read.
    fn text_pieces(&self, id: i64) -> EntryTextPieces;
    /// The collected context's pieces the entry keeps, in their order; none
    /// when it keeps none or they can't be read.
    fn context_pieces(&self, id: i64) -> Vec<ContextPiece>;
    /// Puts a new transcription, and its post-processing if any, on top of
    /// the entry's versions.
    fn add_transcription(&self, id: i64, new: NewTranscription) -> Result<()>;
    /// Stores a post-processing of the entry where `target` says.
    fn store_post_processing(
        &self,
        id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> Result<StoredPostProcessing>;
    /// Stores the entry's text pieces in place of those it kept.
    fn record_text_pieces(&self, id: i64, pieces: &EntryTextPieces) -> Result<()>;
    /// Stores the entry's word replacements and, when asked for
    /// (`context_entry_ids`), the entries sent along as context; its window
    /// stays.
    fn record_context(
        &self,
        id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> Result<()>;
    /// Stores what became of the entry's context when it was post-processed;
    /// `None`: none was looked for.
    fn record_context_outcome(&self, id: i64, outcome: Option<&EntryContextOutcome>) -> Result<()>;
    /// Marks the entry's selection as sent.
    fn mark_selection_sent(&self, id: i64) -> Result<()>;
    /// Adds a request whose result no version keeps to the entry's failed
    /// requests, for History's line "Sent".
    fn add_failed_request(&self, id: i64, request: &FailedRequest) -> Result<()>;
    /// Keeps `step` as the entry's last post-processing that gave no text.
    fn keep_failed_step(&self, id: i64, step: &FailedStep) -> Result<()>;
    /// Keeps that a transcription of the entry was tried and gave no text, so
    /// that it no longer counts as never transcribed
    /// (`DictationRecord::not_transcribed`).
    fn transcription_tried(&self, id: i64) -> Result<()>;
    /// Keeps why the server didn't write the entry's text; `None` forgets it.
    fn keep_server_needed(&self, id: i64, reason: Option<ServerNeeded>) -> Result<()>;
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

//! DanyWhere: History and its recordings as the background jobs of
//! `danywhere-transcription` reach them: the core's ports
//! `job_history::EntryAudio` and `job_history::JobHistory` on
//! [`HistoryManager`]. What a job stores waits for a clearing's step under
//! way (`history_clear::write_turn`), and so does what it reads of its
//! entry: a large step keeps reading from everybody too, and the job would
//! fail, or go on as if the entry had no pieces.

use std::path::Path;

use anyhow::{anyhow, Result};
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::dictation_context::{EntryContextOutcome, WordReplacement};
use danywhere_core::failed_request::FailedRequest;
use danywhere_core::failed_step::FailedStep;
use danywhere_core::history_entry::{EntryTextPieces, HistoryEntry};
use danywhere_core::history_versions::{
    NewTranscription, PostProcessTarget, PostProcessed, StoredPostProcessing,
};
use danywhere_core::job_history::{EntryAudio, JobHistory};
use danywhere_core::server_dictation::ServerNeeded;

use crate::history::HistoryManager;
use crate::recording::names::take_recording_name;
use crate::recording::{read_recording_samples, save_recording};

impl EntryAudio for HistoryManager {
    fn recording_samples(&self, entry: &HistoryEntry) -> Result<Vec<f32>> {
        HistoryManager::recording_samples_in(entry, self.recordings_dir())
    }

    fn instruction_samples(&self, file: &str) -> Result<Vec<f32>> {
        read_recording_samples(self.recordings_dir().join(file))
    }
}

impl JobHistory for HistoryManager {
    fn entry(&self, id: i64) -> Result<Option<HistoryEntry>> {
        let _turn = self.write_turn.wait();
        danywhere_core::runtime::block_on(self.get_entry_by_id(id))
    }

    fn add_file(&self, samples: Vec<f32>, source_name: String) -> Result<HistoryEntry> {
        // DanyWhere: a name of its own, even beside a file transcribed in
        // the same millisecond; taken by an empty file, which the
        // recording replaces.
        let file_name = take_recording_name(
            self.recordings_dir(),
            &format!("handy-file-{}", chrono::Utc::now().timestamp_millis()),
        )
        .map_err(|not_taken| anyhow!("Couldn't create the recording: {}", not_taken.error))?;
        let recording = self.get_audio_file_path(&file_name);
        // Written aside and renamed, so a crash never leaves a partial one.
        let partial = recording.with_file_name(format!("{file_name}.partial"));
        if let Err(e) = save_recording(&partial, &samples)
            .and_then(|()| std::fs::rename(&partial, &recording).map_err(Into::into))
        {
            remove_recording(&partial);
            remove_recording(&recording);
            return Err(e);
        }
        drop(samples);
        self.save_file_entry(file_name, source_name)
            .inspect_err(|_| remove_recording(&recording))
    }

    fn text_pieces(&self, id: i64) -> EntryTextPieces {
        let _turn = self.write_turn.wait();
        self.entry_text_pieces_or_none(id)
    }

    fn context_pieces(&self, id: i64) -> Vec<ContextPiece> {
        let _turn = self.write_turn.wait();
        self.entry_pieces_or_none(id)
    }

    fn add_transcription(&self, id: i64, new: NewTranscription) -> Result<()> {
        HistoryManager::add_transcription(self, id, new).map(|_| ())
    }

    fn store_post_processing(
        &self,
        id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> Result<StoredPostProcessing> {
        HistoryManager::store_post_processing(self, id, target, result)
    }

    fn record_text_pieces(&self, id: i64, pieces: &EntryTextPieces) -> Result<()> {
        self.record_entry_text_pieces(id, pieces)
    }

    fn record_context(
        &self,
        id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> Result<()> {
        self.record_entry_context(id, None, word_replacements, context_entry_ids)
    }

    fn record_context_outcome(&self, id: i64, outcome: Option<&EntryContextOutcome>) -> Result<()> {
        HistoryManager::record_context_outcome(self, id, outcome)
    }

    fn mark_selection_sent(&self, id: i64) -> Result<()> {
        HistoryManager::mark_selection_sent(self, id)
    }

    fn add_failed_request(&self, id: i64, request: &FailedRequest) -> Result<()> {
        HistoryManager::add_failed_request(self, id, request)
    }

    fn keep_failed_step(&self, id: i64, step: &FailedStep) -> Result<()> {
        HistoryManager::keep_failed_step(self, id, step)
    }

    fn transcription_tried(&self, id: i64) -> Result<()> {
        HistoryManager::transcription_tried(self, id)
    }

    fn keep_server_needed(&self, id: i64, reason: Option<ServerNeeded>) -> Result<()> {
        HistoryManager::keep_server_needed(self, id, reason)
    }
}

/// Best-effort cleanup; the caller is already reporting the failure.
fn remove_recording(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            log::error!("Failed to remove {}: {}", path.display(), e);
        }
    }
}

#[cfg(test)]
mod tests;

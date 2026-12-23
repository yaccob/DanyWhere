//! A History in memory for the tests of the background jobs.

use super::{EntryAudio, JobHistory};
use crate::collected_context::ContextPiece;
use crate::dictation_context::{EntryContextOutcome, WordReplacement};
use crate::failed_request::FailedRequest;
use crate::failed_step::FailedStep;
use crate::history_entry::{EntryTextPieces, HistoryEntry};
use crate::history_versions::{
    apply_post_processing, refuse_blank, test_entry, with_new_transcription, NewTranscription,
    PostProcessTarget, PostProcessed, StoredPostProcessing, VersionStep,
};
use crate::server_dictation::ServerNeeded;
use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What the fake holds.
#[derive(Default)]
pub struct Held {
    /// The entries, by their id.
    pub entries: HashMap<i64, HistoryEntry>,
    /// The audio, by its file's name.
    pub audio: HashMap<String, Vec<f32>>,
    pub text_pieces: HashMap<i64, EntryTextPieces>,
    pub context_pieces: HashMap<i64, Vec<ContextPiece>>,
    pub failed_requests: Vec<(i64, FailedRequest)>,
    pub failed_steps: Vec<(i64, FailedStep)>,
    pub server_needed: Vec<(i64, Option<ServerNeeded>)>,
    /// The entries whose selection was marked as sent.
    pub selection_sent: Vec<i64>,
    /// Every call that writes, by its method's name and its entry, in the
    /// order they came, the refused ones too.
    pub writes: Vec<(&'static str, i64)>,
    /// The methods that fail, by name.
    pub refused: Vec<&'static str>,
}

/// History in memory: its versions change by the core's own rules, and
/// every write is noted. A method named in [`Held::refused`] fails.
#[derive(Default)]
pub struct FakeJobHistory(Mutex<Held>);

impl FakeJobHistory {
    /// A History that holds `entry`, with `recording` as its audio.
    pub fn holding(entry: HistoryEntry, recording: Vec<f32>) -> Self {
        let fake = Self::default();
        {
            let mut held = fake.held();
            held.audio.insert(entry.file_name.clone(), recording);
            held.entries.insert(entry.id, entry);
        }
        fake
    }

    /// Makes `method` fail from now on.
    pub fn refuse(&self, method: &'static str) {
        self.held().refused.push(method);
    }

    /// What it holds, to read or to change.
    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The entry `id` as it is now.
    pub fn now(&self, id: i64) -> HistoryEntry {
        self.held().entries.get(&id).cloned().expect("the entry")
    }

    /// Notes the write `method` on entry `id`, or fails where it is refused.
    fn write(&self, method: &'static str, id: i64) -> Result<MutexGuard<'_, Held>> {
        let mut held = self.held();
        held.writes.push((method, id));
        if held.refused.contains(&method) {
            return Err(anyhow!("the fake History refuses {method}"));
        }
        Ok(held)
    }

    fn change<T>(
        &self,
        method: &'static str,
        id: i64,
        change: impl FnOnce(&mut HistoryEntry) -> T,
    ) -> Result<T> {
        let mut held = self.write(method, id)?;
        let entry = held.entries.get_mut(&id);
        entry
            .map(change)
            .ok_or_else(|| anyhow!("no entry {id} in the fake History"))
    }
}

impl EntryAudio for FakeJobHistory {
    fn recording_samples(&self, entry: &HistoryEntry) -> Result<Vec<f32>> {
        if entry.recording_removed {
            return Err(anyhow!("the recording was removed"));
        }
        self.instruction_samples(&entry.file_name)
    }

    fn instruction_samples(&self, file: &str) -> Result<Vec<f32>> {
        let held = self.held();
        held.audio
            .get(file)
            .cloned()
            .ok_or_else(|| anyhow!("no {file} in the fake History"))
    }
}

impl JobHistory for FakeJobHistory {
    fn entry(&self, id: i64) -> Result<Option<HistoryEntry>> {
        Ok(self.held().entries.get(&id).cloned())
    }

    fn add_file(&self, samples: Vec<f32>, source_name: String) -> Result<HistoryEntry> {
        let id = self.held().entries.keys().max().map_or(1, |id| id + 1);
        let mut held = self.write("add_file", id)?;
        let entry = HistoryEntry {
            id,
            file_name: format!("handy-file-{id}.opus"),
            source_name: Some(source_name),
            ..test_entry(Vec::new())
        };
        held.audio.insert(entry.file_name.clone(), samples);
        held.entries.insert(id, entry.clone());
        Ok(entry)
    }

    fn text_pieces(&self, id: i64) -> EntryTextPieces {
        self.held()
            .text_pieces
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    fn context_pieces(&self, id: i64) -> Vec<ContextPiece> {
        self.held()
            .context_pieces
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    fn add_transcription(&self, id: i64, new: NewTranscription) -> Result<()> {
        self.change("add_transcription", id, |entry| {
            refuse_blank(&new)?;
            entry.versions = with_new_transcription(&entry.versions, &new, 0);
            entry.post_process_requested = new.post_process_requested;
            entry.transcription_model = new.model;
            if new.spoken_instruction.is_some() {
                entry.spoken_instruction = new.spoken_instruction;
            }
            Ok(())
        })?
    }

    fn store_post_processing(
        &self,
        id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> Result<StoredPostProcessing> {
        self.change("store_post_processing", id, |entry| {
            let mut step = VersionStep::ai(Some(0), &result);
            step.added_later = true;
            let applied = apply_post_processing(&entry.versions, target, &result.text, step);
            let versions = applied.unwrap_or_else(|| entry.versions.clone());
            // Only the request of the top changed: no new text.
            let unchanged = versions
                .iter()
                .map(|version| &version.text)
                .eq(entry.versions.iter().map(|version| &version.text));
            entry.versions = versions;
            entry.post_process_requested = true;
            StoredPostProcessing {
                entry: entry.clone(),
                unchanged,
            }
        })
    }

    fn record_text_pieces(&self, id: i64, pieces: &EntryTextPieces) -> Result<()> {
        self.write("record_text_pieces", id)?
            .text_pieces
            .insert(id, pieces.clone());
        Ok(())
    }

    fn record_context(
        &self,
        id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> Result<()> {
        self.change("record_context", id, |entry| {
            entry.window_context.word_replacements = word_replacements.to_vec();
            if let Some(ids) = context_entry_ids {
                entry.window_context.context_requested = true;
                entry.window_context.context_entry_ids = ids.to_vec();
            }
        })
    }

    fn record_context_outcome(&self, id: i64, outcome: Option<&EntryContextOutcome>) -> Result<()> {
        self.change("record_context_outcome", id, |entry| {
            entry.window_context.context_outcome = outcome.cloned();
        })
    }

    fn mark_selection_sent(&self, id: i64) -> Result<()> {
        self.write("mark_selection_sent", id)?
            .selection_sent
            .push(id);
        Ok(())
    }

    fn add_failed_request(&self, id: i64, request: &FailedRequest) -> Result<()> {
        self.write("add_failed_request", id)?
            .failed_requests
            .push((id, request.clone()));
        Ok(())
    }

    fn keep_failed_step(&self, id: i64, step: &FailedStep) -> Result<()> {
        self.write("keep_failed_step", id)?
            .failed_steps
            .push((id, step.clone()));
        Ok(())
    }

    fn transcription_tried(&self, id: i64) -> Result<()> {
        self.change("transcription_tried", id, |entry| {
            if let Some(record) = entry.dictation.as_mut() {
                record.not_transcribed = false;
            }
        })
    }

    fn keep_server_needed(&self, id: i64, reason: Option<ServerNeeded>) -> Result<()> {
        self.write("keep_server_needed", id)?
            .server_needed
            .push((id, reason));
        Ok(())
    }
}

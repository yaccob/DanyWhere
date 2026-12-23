//! DanyWhere: the port `History` of `FakePorts`: a real History in a
//! folder of the test's own, saved into as the app saves.

use super::*;

impl History for FakePorts {
    /// Saves as the app does, and counts the save until it ends, so a test
    /// sees the folder as it stays ([`FakePorts::recordings`]).
    fn save_recording(&self, samples: Vec<f32>, note: DictationNote) -> (String, RecordingSave) {
        let _visit = self.0.whereabouts.enter("save_recording");
        let (file_name, saving) =
            save_recording_with_note(self.0.history.recordings_dir(), samples, note);
        self.0.saves_started.fetch_add(1, Ordering::SeqCst);
        *self.0.recording.lock().unwrap() = Some(file_name.clone());
        let (save_fails, check_fails, hold) = {
            let script = self.script();
            (
                script.recording_save_fails,
                script.recording_check_fails,
                script.hold_recording_save.clone(),
            )
        };
        let ports = self.clone();
        let name = file_name.clone();
        let saving = danywhere_core::runtime::spawn(async move {
            if let Some(hold) = hold {
                let _ = danywhere_core::runtime::spawn_blocking(move || hold.pass()).await;
            }
            let saved = saving
                .await
                .unwrap_or_else(|e| Err((false, anyhow::anyhow!("the save panicked: {e}"))));
            ports.0.written.lock().unwrap().push(name.clone());
            ports.0.written_told.notify_all();
            let saved = saved
                .and_then(|()| match save_fails {
                    // Written, then failed: what of it is there stays behind.
                    Some(error) => Err((false, anyhow::anyhow!(error))),
                    None => Ok(()),
                })
                .and_then(|()| {
                    if check_fails {
                        Err((true, anyhow::anyhow!("decoded fewer samples than recorded")))
                    } else {
                        Ok(())
                    }
                });
            // The flow shows the row right after it started the save, and
            // nothing else until it awaits the save: the point is taken
            // once both are there, whichever came first, so a thread left
            // waiting on a busy machine changes nothing.
            let waiting = ports.clone();
            let _ = danywhere_core::runtime::spawn_blocking(move || {
                waiting.wait_for_row(&name, Duration::from_secs(10))
            })
            .await;
            ports.checkpoint("recorded");
            ports.0.saves_ended.fetch_add(1, Ordering::SeqCst);
            saved
        });
        (file_name, saving)
    }

    fn discard_recording(&self, file_name: &str) {
        let _visit = self.0.whereabouts.enter("discard_recording");
        self.0.history.discard_recording(file_name);
    }

    fn keep_note(&self, file_name: &str, note: &DictationNote) {
        let _visit = self.0.whereabouts.enter("keep_note");
        let before = self.0.events.lock().unwrap().len();
        self.0
            .notes_kept
            .lock()
            .unwrap()
            .push((note.clone(), before));
        self.0
            .history
            .keep_note(file_name, note)
            .expect("keep the note");
    }

    /// The note with the whole entry, kept apart from those the flow keeps
    /// before it ([`FakePorts::notes_kept`]).
    fn keep_entry(&self, file_name: &str, note: &DictationNote) {
        let _visit = self.0.whereabouts.enter("keep_entry");
        assert!(note.unsaved.is_some(), "the note holds the entry");
        self.0
            .history
            .keep_note(file_name, note)
            .expect("keep the entry's note");
    }

    /// At once, so what a dictation does comes in a fixed order; on
    /// History's queue where the script says so, as in the app.
    fn for_history(&self, job: Box<dyn FnOnce() + Send>) {
        let _visit = self.0.whereabouts.enter("for_history");
        if self.script().history_apart {
            self.0.history.save_queue().push(job);
        } else {
            job();
        }
    }

    fn save_entry(
        &self,
        entry: HistoryEntry,
        instruction_audio: &[f32],
    ) -> anyhow::Result<HistoryEntry> {
        let _visit = self.0.whereabouts.enter("save_entry");
        self.checkpoint("saving");
        let fails = self.script().entry_save_fails;
        if let Some(error) = fails {
            return Err(anyhow::anyhow!(error));
        }
        self.0.history.save_new_entry(entry, instruction_audio)
    }

    /// Stores it without telling anyone: the events the tests compare are
    /// the flow's, and the app's History tells the frontend by itself
    /// (`dictation_record_history`).
    fn record_entry_delivered(
        &self,
        entry_id: i64,
        delivered: &danywhere_core::dictation_record::RecordedDelivery,
    ) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("record_entry_delivered");
        self.0
            .history
            .record_entry_delivered_quietly(entry_id, delivered)
    }

    fn record_entry_context(
        &self,
        entry_id: i64,
        window: Option<&CapturedApp>,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("record_entry_context");
        self.0
            .history
            .record_entry_context(entry_id, window, word_replacements, context_entry_ids)
    }

    /// Stores it without telling anyone, as [`Self::record_entry_delivered`]
    /// does, and keeps what it was given
    /// ([`FakePorts::context_outcomes`]).
    fn record_context_outcome(
        &self,
        entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("record_context_outcome");
        self.0
            .context_outcomes
            .lock()
            .unwrap()
            .push((entry_id, outcome.cloned()));
        self.0
            .history
            .record_context_outcome_quietly(entry_id, outcome)
    }

    fn record_entry_pieces(
        &self,
        entry_id: i64,
        pieces: &[danywhere_core::collected_context::ContextPiece],
    ) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("record_entry_pieces");
        self.0.history.record_entry_pieces(entry_id, pieces)
    }

    fn record_entry_text_pieces(
        &self,
        entry_id: i64,
        pieces: &danywhere_core::history_entry::EntryTextPieces,
    ) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("record_entry_text_pieces");
        self.0.history.record_entry_text_pieces(entry_id, pieces)
    }

    fn remember(&self, made: MadeWith) {
        let _visit = self.0.whereabouts.enter("remember");
        self.record(Event::Remember {
            entry_id: made.entry_id,
            profile_id: made.profile_id,
            end_id: made.end.id,
        });
    }

    fn recording_not_saved(&self, entry_id: i64) -> anyhow::Result<()> {
        let _visit = self.0.whereabouts.enter("recording_not_saved");
        self.0.history.recording_not_saved(entry_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dictation tests' History never waits for the disk: a commit
    /// that waits for a flush takes as long as the machine's disk does,
    /// which on a busy CI machine is seconds, longer than a dictation may
    /// take ([`FakePorts::expect_finished`]).
    #[test]
    fn the_history_of_the_fakes_never_waits_for_the_disk() {
        let ports = FakePorts::new(Script::default());
        assert_eq!(
            ports.history().commit_mode().expect("commit mode"),
            (0, "memory".to_string())
        );
    }
}

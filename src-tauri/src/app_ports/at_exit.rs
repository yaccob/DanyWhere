//! DanyWhere: the app at its end, for the dictation under way then
//! (`danywhere_core::dictation_flow::at_exit`): the recorder, the text a
//! spoken instruction cut off, and History's recordings folder; and for what
//! of the editor's sheet no write put on the disk yet
//! (`danywhere_core::editor_sheet`).

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::dictation_flow::at_exit::{self, EndingApp};
use danywhere_core::dictation_flow::in_progress::{DictationNote, InProgressBoard};
use danywhere_core::dictation_flow::instruction::InstructionSlot;
use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_coordinator::DictationPhase;
use danywhere_storage::history::HistoryManager;
use log::warn;
use tauri::{AppHandle, Manager};

/// How long the app's end waits for all of it, as long as for History's
/// save: the recorder's stop and the saving run on a thread of their own, so
/// a microphone that doesn't answer doesn't keep the app from ending.
const KEPT_WITHIN: Duration = crate::last_dictation::AT_THE_END;

/// What the app's end reads and writes, without the `AppHandle`.
pub(crate) struct Ending<'a> {
    pub phase: &'a dyn Fn() -> DictationPhase,
    pub settings: &'a dyn Fn() -> AppSettings,
    pub recorder: &'a AudioRecordingManager,
    pub instruction: &'a InstructionSlot,
    pub in_progress: &'a InProgressBoard,
    /// History's recordings folder.
    pub recordings: PathBuf,
}

impl EndingApp for Ending<'_> {
    fn phase(&self) -> DictationPhase {
        (self.phase)()
    }

    fn settings(&self) -> AppSettings {
        (self.settings)()
    }

    fn take_recording(&self) -> Option<Vec<Vec<f32>>> {
        let text = self.instruction.text_audio();
        let recorded = self.recorder.take_at_exit()?;
        Some(text.into_iter().chain([recorded]).collect())
    }

    fn keep(&self, samples: Vec<f32>, note: DictationNote) -> Result<String, String> {
        danywhere_storage::dictation_history::save_recording_now(&self.recordings, &samples, &note)
            .map_err(|e| e.to_string())
    }

    fn saved_bytes(&self) -> Option<u64> {
        let dictation = self.in_progress.current()?;
        std::fs::metadata(self.recordings.join(dictation.file_name))
            .ok()
            .map(|file| file.len())
    }

    fn wait(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Keeps the dictation under way for the next start, once per end of the
/// app. A run without a window has none.
pub(crate) fn keep_dictation(app: &AppHandle) {
    let (done, finished) = mpsc::channel();
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("dictation-at-exit".into())
        .spawn(move || {
            keep(&handle);
            let _ = done.send(());
        });
    if let Err(e) = spawned {
        warn!("No thread to keep the dictation under way at the app's end: {e}");
        return;
    }
    if finished.recv_timeout(KEPT_WITHIN).is_err() {
        warn!("The dictation under way wasn't kept within {KEPT_WITHIN:?}; the app ends");
    }
}

/// Writes what of the editor's sheet isn't on the disk yet, on a thread of
/// its own, so a disk that doesn't answer doesn't keep the app from ending.
pub(crate) fn keep_editor_sheet(app: &AppHandle) {
    let Some(sheet) = super::windows::editor_sheet(app) else {
        return;
    };
    let (done, finished) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("editor-at-exit".into())
        .spawn(move || {
            let _ = done.send(sheet.write_rest());
        });
    if let Err(e) = spawned {
        warn!("No thread to write the editor's sheet at the app's end: {e}");
        return;
    }
    match finished.recv_timeout(KEPT_WITHIN) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => warn!("The editor's last changes aren't kept at the app's end: {e}"),
        Err(_) => warn!("The editor's sheet wasn't written within {KEPT_WITHIN:?}; the app ends"),
    }
}

fn keep(app: &AppHandle) {
    let (Some(recorder), Some(history), Some(dictation), Some(board)) = (
        app.try_state::<Arc<AudioRecordingManager>>(),
        app.try_state::<Arc<HistoryManager>>(),
        app.try_state::<danywhere_core::dictation_state::DictationState>(),
        app.try_state::<InProgressBoard>(),
    ) else {
        return;
    };
    at_exit::keep_dictation(
        &Ending {
            phase: &|| crate::app_surface::phase_now(app),
            settings: &|| crate::settings_store::get_settings(app),
            recorder: &recorder,
            instruction: dictation.instruction(),
            in_progress: &board,
            recordings: history.recordings_dir().to_path_buf(),
        },
        KEPT_WITHIN,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_audio::recorder::fake_microphone;
    use danywhere_core::decode_policy::VadPolicy;
    use danywhere_core::dictation_flow::in_progress::DictationInProgress;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::settings::RecordingStorageLimit;
    use danywhere_core::transcription_coordinator::FlowStep;
    use std::path::Path;

    const RECORDING: DictationPhase = DictationPhase::Recording {
        locked: false,
        shown: true,
    };

    fn history(folder: &Path) -> HistoryManager {
        HistoryManager::open_without_flushes(
            folder,
            Arc::new(RecordingSink::default()),
            Arc::new(RecordingStorageLimit::default),
        )
        .expect("History opens")
    }

    /// The app ends in `phase` while its microphone has heard `spoken`;
    /// then the next start: how many samples each entry it makes has.
    fn after_the_end(folder: &Path, phase: DictationPhase, spoken: &[f32]) -> Vec<usize> {
        let mic = fake_microphone::mic();
        let mut settings = fake_microphone::settings();
        settings.vad_enabled = false;
        let recorder = fake_microphone::manager(&mic, settings.clone());
        recorder
            .try_start_recording("start", VadPolicy::Disabled, None)
            .expect("it records");
        fake_microphone::play(&mic, spoken);
        let recordings = history(folder).recordings_dir().to_path_buf();
        fake_microphone::while_streaming(&mic, || {
            at_exit::keep_dictation(
                &Ending {
                    phase: &|| phase,
                    settings: &|| settings.clone(),
                    recorder: &recorder,
                    instruction: &InstructionSlot::new(),
                    in_progress: &InProgressBoard::default(),
                    recordings: recordings.clone(),
                },
                KEPT_WITHIN,
            )
        });
        // The next start comes at once, as after a restart of the app's own.
        let next = history(folder);
        next.keep_recordings_without_entry()
            .expect("the next start looks")
            .iter()
            .map(|entry| {
                assert_eq!(entry.transcription_text, "", "it waits for its text");
                assert!(
                    entry
                        .dictation
                        .as_ref()
                        .is_some_and(|record| record.not_transcribed),
                    "nobody tried to transcribe it"
                );
                danywhere_storage::recording::read_recording_samples(
                    recordings.join(&entry.file_name),
                )
                .expect("it plays")
                .len()
            })
            .collect()
    }

    #[test]
    fn a_recording_running_as_the_app_ends_is_in_history_at_the_next_start() {
        let folder = tempfile::tempdir().expect("a folder");
        let spoken = fake_microphone::speech(24_000);
        assert_eq!(after_the_end(folder.path(), RECORDING, &spoken), [24_000]);
    }

    #[test]
    fn a_secret_recording_is_not() {
        let folder = tempfile::tempdir().expect("a folder");
        let secret = DictationPhase::Recording {
            locked: false,
            shown: false,
        };
        let spoken = fake_microphone::speech(24_000);
        assert!(after_the_end(folder.path(), secret, &spoken).is_empty());
    }

    /// The flow saves the recording in the background, a moment after the
    /// app was asked to end.
    #[test]
    fn a_recording_being_saved_is_on_the_disk_before_the_app_ends() {
        let folder = tempfile::tempdir().expect("a folder");
        let recordings = history(folder.path()).recordings_dir().to_path_buf();
        let mic = fake_microphone::mic();
        let recorder = fake_microphone::manager(&mic, fake_microphone::settings());
        let board = InProgressBoard::default();
        board.show(&DictationInProgress::recorded("handy-1.opus", 1));
        let file = recordings.join("handy-1.opus");
        std::fs::write(&file, b"").expect("its name is taken");
        let written = file.clone();
        let flow = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(written, b"audio").expect("saved");
        });
        at_exit::keep_dictation(
            &Ending {
                phase: &|| DictationPhase::Processing {
                    step: FlowStep::Transcribing,
                    cancelled: false,
                },
                settings: &fake_microphone::settings,
                recorder: &recorder,
                instruction: &InstructionSlot::new(),
                in_progress: &board,
                recordings,
            },
            KEPT_WITHIN,
        );
        assert_eq!(std::fs::read(&file).expect("it is there"), b"audio");
        flow.join().expect("the flow");
    }
}

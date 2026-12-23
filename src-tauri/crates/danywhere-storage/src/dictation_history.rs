//! The History's half of the dictation flow's port `History`
//! (`dictation_flow::ports::History`): saving a dictation's recording in the
//! background. The app's `AppPorts` and the dictation tests' fakes answer
//! the port with this and with
//! `HistoryManager`'s own methods; what a dictation remembers for a redo
//! (`remember`) is the core's, not the History's.

use std::path::Path;

use danywhere_core::dictation_flow::in_progress::DictationNote;
use danywhere_core::dictation_flow::RecordingSave;
#[cfg(any(test, feature = "test-support"))]
use danywhere_core::history_entry::HistoryEntry;
use log::warn;

#[cfg(any(test, feature = "test-support"))]
use crate::history::HistoryManager;

/// Starts saving a dictation's recording `samples` in `recordings_dir`
/// (History's) and checking it by decoding it, in the background; its file
/// name (`History::save_recording`).
pub fn save_recording_in_background(
    recordings_dir: &Path,
    samples: Vec<f32>,
) -> (String, RecordingSave) {
    save_recording_in_background_at(recordings_dir, samples, chrono::Utc::now().timestamp())
}

/// [`save_recording_in_background`] for a recording stopped at `seconds`
/// (Unix seconds). DanyWhere: its name is taken here, before the dictation
/// is transcribed, so that a second dictation stopped in the same second
/// gets a name of its own (`recording::names::take_recording_name`); only
/// the audio is written in the background, over the file that took it.
pub fn save_recording_in_background_at(
    recordings_dir: &Path,
    samples: Vec<f32>,
    seconds: i64,
) -> (String, RecordingSave) {
    save_with_note_at(recordings_dir, samples, seconds, None)
}

/// DanyWhere: [`save_recording_in_background`] for a dictation whose
/// recording ended now, with what is known of it, `note`: the background
/// task writes the note beside the recording before its audio
/// (`History::save_recording`), so nothing is written before the
/// dictation's transcription starts, and a cancel that waits for the task
/// finds the note to delete. A note that can't be written only warns.
pub fn save_recording_with_note(
    recordings_dir: &Path,
    samples: Vec<f32>,
    note: DictationNote,
) -> (String, RecordingSave) {
    save_with_note_at(
        recordings_dir,
        samples,
        chrono::Utc::now().timestamp(),
        Some(note),
    )
}

/// [`save_recording_in_background_at`] with the note to write first.
fn save_with_note_at(
    recordings_dir: &Path,
    samples: Vec<f32>,
    seconds: i64,
    note: Option<DictationNote>,
) -> (String, RecordingSave) {
    let sample_count = samples.len();
    let (file_name, taken) = match crate::recording::names::take_recording_name(
        recordings_dir,
        &format!("handy-{seconds}"),
    ) {
        Ok(name) => (name, Ok(())),
        // A name nothing belonged to, so that the dictation's entry and
        // a cancel name no other dictation's file.
        Err(not_taken) => (not_taken.name, Err(not_taken.error)),
    };
    let path = recordings_dir.join(&file_name);
    let dir = recordings_dir.to_path_buf();
    let name = file_name.clone();
    let saving = danywhere_core::runtime::spawn_blocking(move || {
        if let Some(note) = note.filter(|_| taken.is_ok()) {
            if let Err(e) = crate::recordings_without_entry::write_note(&dir, &name, &note) {
                warn!("Couldn't keep the note of {name} until its entry is saved: {e}");
            }
        }
        taken
            .map_err(|e| (false, anyhow::Error::from(e)))
            .and_then(|()| {
                crate::recording::save_recording(&path, &samples).map_err(|e| (false, e))
            })
            .and_then(|()| {
                crate::recording::verify_recording(&path, sample_count).map_err(|e| (true, e))
            })
    });
    (file_name, saving)
}

/// DanyWhere: saves a recording the app's end cut short, `samples`, with
/// its `note` first, before it returns; its file name
/// (`dictation_flow::at_exit`). As WAV, which is far quicker than Opus (0.1 s
/// for ten minutes, 0.6 s for an hour, in a release build on an M6), since
/// the app's end waits a second at most; the next start turns it into Opus
/// (`HistoryManager::convert_wav_recordings`). Not
/// read again to check it: the process ends next. What couldn't be saved
/// leaves no file.
pub fn save_recording_now(
    recordings_dir: &Path,
    samples: &[f32],
    note: &DictationNote,
) -> anyhow::Result<String> {
    // Takes the stem, for either format.
    let taken = crate::recording::names::take_recording_name(
        recordings_dir,
        &format!("handy-{}", chrono::Utc::now().timestamp()),
    )
    .map_err(|not_taken| not_taken.error)?;
    let opus = recordings_dir.join(&taken);
    let wav = opus.with_extension("wav");
    let partial = opus.with_extension("wav.partial");
    let name = Path::new(&taken)
        .with_extension("wav")
        .to_string_lossy()
        .into_owned();
    let note_file = recordings_dir.join(crate::recordings_without_entry::note_file_name(&name));
    if let Err(e) = crate::recordings_without_entry::write_note(recordings_dir, &name, note) {
        warn!("Couldn't keep the note of {name} for the next start: {e}");
    }
    let saved = crate::recording::save_wav_file(&partial, samples)
        .and_then(|()| Ok(std::fs::rename(&partial, &wav)?));
    let _ = std::fs::remove_file(&opus);
    if let Err(e) = saved {
        let _ = std::fs::remove_file(&partial);
        let _ = std::fs::remove_file(&note_file);
        return Err(e);
    }
    Ok(name)
}

/// The entry `entry_id` of `history`, for tests; `None` when it is gone or
/// can't be read.
#[cfg(any(test, feature = "test-support"))]
pub fn entry_in(history: &HistoryManager, entry_id: i64) -> Option<HistoryEntry> {
    danywhere_core::runtime::block_on(history.get_entry_by_id(entry_id))
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::history_entry::TranscribedWith;
    use danywhere_core::settings::RecordingStorageLimit;
    use std::sync::Arc;

    fn tone(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.3)
            .collect()
    }

    fn open_history(dir: &Path) -> HistoryManager {
        HistoryManager::open(
            dir,
            Arc::new(RecordingSink::default()),
            Arc::new(RecordingStorageLimit::default),
        )
        .expect("open history")
    }

    /// The next start finds it with what its note says, plays it, and has it
    /// as Opus like every other.
    #[test]
    fn a_recording_the_app_s_end_cut_short_is_there_whole_at_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = open_history(dir.path()).recordings_dir().to_path_buf();
        let note = DictationNote {
            server_in_use: Some(true),
            ..DictationNote::default()
        };
        let samples = tone(40_000);
        let first = save_recording_now(&folder, &samples, &note).expect("saved");
        let second = save_recording_now(&folder, &samples, &note).expect("saved");
        assert_ne!(first, second, "two in one second");
        let mut files: Vec<_> = std::fs::read_dir(&folder)
            .expect("the folder")
            .map(|file| {
                file.expect("a file")
                    .file_name()
                    .into_string()
                    .expect("a name")
            })
            .collect();
        files.sort();
        let mut expected = vec![
            first.clone(),
            format!("{first}.note.json"),
            second.clone(),
            format!("{second}.note.json"),
        ];
        expected.sort();
        assert_eq!(files, expected, "nothing else is left");

        std::thread::sleep(std::time::Duration::from_millis(1100));
        let next = open_history(dir.path());
        let made = next.keep_recordings_without_entry().expect("entries");
        assert_eq!(made.len(), 2);
        next.convert_wav_recordings().expect("converted");
        for entry in made {
            let entry = entry_in(&next, entry.id).expect("the entry");
            assert!(entry.file_name.ends_with(".opus"), "{}", entry.file_name);
            let read = HistoryManager::recording_samples_in(&entry, &folder).expect("it plays");
            assert_eq!(read.len(), samples.len());
        }
    }

    /// The app ends during a recording while History is being cleared, by
    /// hand and with every entry: the end finishes the clearing after the
    /// recording is kept, and takes only what the clearing took.
    #[test]
    fn a_clearing_the_end_finishes_leaves_the_recording_it_cut_short() {
        use danywhere_core::history_clear::{ClearRequest, ClearScope};
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open_history(dir.path());
        let folder = history.recordings_dir().to_path_buf();
        let old = folder.join("handy-1000.wav");
        crate::recording::save_wav_file(&old, &tone(8_000)).expect("an old recording");
        let made_with = danywhere_core::history_entry::TranscribedWith {
            language: None,
            model: None,
            server: None,
        };
        history
            .save_entry(
                "handy-1000.wav".into(),
                "words".into(),
                false,
                None,
                made_with,
            )
            .expect("an old entry");
        let request = ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        };
        let batch = history.hide_for_clearing(&request).expect("hidden");
        assert!(batch.is_some());

        let samples = tone(40_000);
        let kept = save_recording_now(&folder, &samples, &DictationNote::default()).expect("saved");
        let finished = history.finish_every_clearing().expect("finished");
        assert_eq!((finished.deleted, finished.left), (1, 0));
        assert!(!old.exists(), "what was cleared is gone");
        assert!(folder.join(&kept).exists(), "the recording cut short stays");

        std::thread::sleep(std::time::Duration::from_millis(1100));
        let next = open_history(dir.path());
        let made = next.keep_recordings_without_entry().expect("entries");
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].file_name, kept);
        let read = HistoryManager::recording_samples_in(&made[0], &folder).expect("it plays");
        assert_eq!(read.len(), samples.len());
    }

    #[test]
    fn a_recording_saved_in_the_background_is_there_and_reads_back_whole() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (name, saving) = save_recording_in_background(dir.path(), tone(8_000));
        let saved = danywhere_core::runtime::block_on(saving).expect("the save runs");
        assert!(
            saved.is_ok(),
            "saved and checked: {:?}",
            saved.err().map(|e| e.1)
        );
        assert!(
            name.starts_with("handy-") && name.ends_with(".opus"),
            "named like every recording: {name}"
        );
        let samples =
            crate::recording::read_recording_samples(dir.path().join(&name)).expect("reads back");
        assert_eq!(samples.len(), 8_000);
    }

    #[test]
    fn a_name_that_cant_be_taken_is_a_save_that_failed() {
        let dir = tempfile::tempdir().expect("temp dir");
        let gone = dir.path().join("not-there");
        let (name, saving) = save_recording_in_background_at(&gone, tone(800), 1_796_430_000);
        assert_eq!(name, "handy-1796430000.opus");
        let saved = danywhere_core::runtime::block_on(saving).expect("the save runs");
        assert!(
            matches!(saved, Err((false, _))),
            "not saved, rather than checked"
        );
        assert!(!gone.exists(), "and nothing written");
    }

    #[test]
    fn an_entry_is_read_back_by_its_id_and_an_unknown_id_is_none() {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open_history(dir.path());
        let entry = history
            .save_entry_with_instruction(
                "handy-1.opus".to_string(),
                "Hallo Welt".to_string(),
                false,
                None,
                TranscribedWith::default(),
                None,
            )
            .expect("save");
        let read = entry_in(&history, entry.id).expect("the entry");
        assert_eq!(read.id, entry.id);
        assert_eq!(read.transcription_text, "Hallo Welt");
        assert!(entry_in(&history, entry.id + 1000).is_none());
    }
}

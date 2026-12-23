use super::*;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::settings::RecordingStorageLimit;
use std::sync::Arc;

/// A History in a folder of its own, reached through the port, and what it
/// told of its entries.
fn history() -> (tempfile::TempDir, HistoryManager, Arc<RecordingSink>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let events = Arc::new(RecordingSink::default());
    let history = HistoryManager::open(
        dir.path(),
        events.clone(),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    )
    .expect("open history");
    (dir, history, events)
}

fn tone(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| 0.3 * (i as f32 * 0.07).sin())
        .collect()
}

fn recordings(history: &HistoryManager) -> Vec<String> {
    let folder = std::fs::read_dir(history.recordings_dir()).expect("the recordings");
    let name = |file: std::io::Result<std::fs::DirEntry>| file.expect("a file").file_name();
    let mut names: Vec<String> = folder
        .map(|file| name(file).to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_file_gets_its_recording_and_its_entry_and_nothing_beside() {
    let (_dir, history, events) = history();
    let port: &dyn JobHistory = &history;

    let first = port
        .add_file(tone(8_000), "talk.wav".to_string())
        .expect("added");
    let second = port
        .add_file(tone(12_000), "talk.wav".to_string())
        .expect("added");

    assert!(first.file_name.starts_with("handy-file-"), "{first:?}");
    assert_eq!(first.source_name.as_deref(), Some("talk.wav"));
    assert_ne!(first.file_name, second.file_name);
    let mut expected = vec![first.file_name.clone(), second.file_name.clone()];
    expected.sort();
    assert_eq!(recordings(&history), expected);
    assert_eq!(port.recording_samples(&first).unwrap().len(), 8_000);
    assert_eq!(port.recording_samples(&second).unwrap().len(), 12_000);
    assert_eq!(
        port.entry(first.id).unwrap().map(|entry| entry.id),
        Some(first.id)
    );
    assert!(port.entry(9_999).unwrap().is_none());
    let told = events.take();
    assert_eq!(told.len(), 2, "one word per entry: {told:?}");
}

#[test]
fn a_file_whose_entry_cannot_be_saved_leaves_no_recording() {
    let (_dir, history, events) = history();
    rusqlite::Connection::open(history.db_path())
        .and_then(|conn| conn.execute_batch("DROP TABLE transcription_history"))
        .expect("the entries' table is gone");

    assert!(JobHistory::add_file(&history, tone(8_000), "talk.wav".to_string()).is_err());

    assert_eq!(recordings(&history), Vec::<String>::new());
    assert!(events.take().is_empty());
}

#[test]
fn a_file_whose_recording_cannot_be_created_gets_no_entry() {
    let (_dir, history, events) = history();
    std::fs::remove_dir_all(history.recordings_dir()).expect("no folder");

    let error = JobHistory::add_file(&history, tone(8_000), "talk.wav".to_string())
        .expect_err("not created");

    assert!(
        error
            .to_string()
            .starts_with("Couldn't create the recording: "),
        "{error}"
    );
    assert!(events.take().is_empty());
}

#[test]
fn an_instructions_audio_is_read_beside_the_recordings() {
    let (_dir, history, _) = history();
    let file = "handy-1-instruction.opus";
    save_recording(history.recordings_dir().join(file), &tone(4_000)).expect("saved");

    assert_eq!(history.instruction_samples(file).unwrap().len(), 4_000);
    assert!(history
        .instruction_samples("handy-2-instruction.opus")
        .is_err());
}

/// The port's names that differ from [`HistoryManager`]'s own reach what
/// they say, and the frontend hears of the entry.
#[test]
fn what_the_port_records_the_entry_keeps() {
    let (_dir, history, events) = history();
    let port: &dyn JobHistory = &history;
    let entry = port
        .add_file(tone(8_000), "talk.wav".to_string())
        .expect("added");
    events.take();

    port.add_transcription(
        entry.id,
        NewTranscription {
            text: "Hallo Jana".to_string(),
            ..Default::default()
        },
    )
    .expect("stored");
    let replaced = WordReplacement {
        original: "Yana".to_string(),
        replacement: "Jana".to_string(),
    };
    port.record_context(entry.id, std::slice::from_ref(&replaced), Some(&[3, 4]))
        .expect("stored");
    port.record_context(entry.id, std::slice::from_ref(&replaced), None)
        .expect("stored, the entries sent along stay");
    let pieces = EntryTextPieces {
        pieces: vec![danywhere_core::history_entry::EntryTextPiece {
            text: "a selected text".to_string(),
            taken_at_ms: 2_000,
            ..Default::default()
        }],
        spoken_from_ms: 1_000,
        ..Default::default()
    };
    port.record_text_pieces(entry.id, &pieces).expect("stored");

    let now = port.entry(entry.id).unwrap().expect("the entry");
    assert_eq!(now.transcription_text, "Hallo Jana");
    assert_eq!(now.window_context.word_replacements, [replaced]);
    assert_eq!(now.window_context.context_entry_ids, [3, 4]);
    assert_eq!(port.text_pieces(entry.id).pieces[0].text, "a selected text");
    assert_eq!(port.context_pieces(entry.id), []);
    let told = events.take();
    assert_eq!(told.len(), 4, "one word per change: {told:?}");
}

//! Two dictations stopped in the same second: each keeps a recording, a
//! transcript and an instruction's audio of its own.

use super::*;
use crate::dictation_history::save_recording_in_background_at;
use crate::history::{spoken_instruction_file_name, HistoryManager};
use crate::recording::read_recording_samples;
use crate::recordings_without_entry::transcript_file_name;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::{SpokenInstruction, TranscribedWith};
use danywhere_core::settings::RecordingStorageLimit;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Barrier};

/// A second of the past, as a dictation's recording is named after.
const SECOND: i64 = 1_796_430_000;

fn tone(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.3)
        .collect()
}

fn open(dir: &Path, limit: RecordingStorageLimit) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(move || limit),
    )
    .expect("open history")
}

/// Saves `samples` as a dictation's recording stopped at `seconds`, as the
/// dictation flow does, and waits for the save; its name.
fn saved(history: &HistoryManager, samples: usize, seconds: i64) -> String {
    let (name, saving) =
        save_recording_in_background_at(history.recordings_dir(), tone(samples), seconds);
    let result = danywhere_core::runtime::block_on(saving).expect("the save runs");
    assert!(
        result.is_ok(),
        "{name} saved and checked: {:?}",
        result.err().map(|e| e.1)
    );
    name
}

fn length_of(history: &HistoryManager, name: &str) -> usize {
    read_recording_samples(history.recordings_dir().join(name))
        .unwrap_or_else(|e| panic!("{name} reads back: {e}"))
        .len()
}

fn files_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .expect("the recordings folder")
        .map(|entry| {
            entry
                .expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn save_entry(
    history: &HistoryManager,
    name: &str,
    text: &str,
    instruction: Option<SpokenInstruction>,
) -> danywhere_core::history_entry::HistoryEntry {
    history
        .save_entry_with_instruction(
            name.to_string(),
            text.to_string(),
            false,
            None,
            TranscribedWith::default(),
            instruction,
        )
        .expect("save the entry")
}

fn entry(history: &HistoryManager, id: i64) -> danywhere_core::history_entry::HistoryEntry {
    crate::dictation_history::entry_in(history, id).expect("the entry")
}

fn plays(history: &HistoryManager, id: i64) -> usize {
    HistoryManager::recording_samples_in(&entry(history, id), history.recordings_dir())
        .expect("its recording plays")
        .len()
}

// Criterion 1.
#[test]
fn two_recordings_of_the_same_second_get_two_names_and_keep_their_audio() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);

    let first = saved(&history, 8_000, SECOND);
    let second = saved(&history, 12_000, SECOND);

    assert_eq!(first, format!("handy-{SECOND}.opus"), "the first as today");
    assert_eq!(second, format!("handy-{SECOND}-2.opus"));
    assert_eq!(length_of(&history, &first), 8_000);
    assert_eq!(length_of(&history, &second), 12_000);

    let a = save_entry(&history, &first, "the first", None);
    let b = save_entry(&history, &second, "the second", None);
    assert_eq!(plays(&history, a.id), 8_000);
    assert_eq!(plays(&history, b.id), 12_000);
}

#[test]
fn a_third_recording_of_the_second_counts_on() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let names: Vec<String> = (0..3).map(|_| saved(&history, 1_000, SECOND)).collect();
    assert_eq!(
        names,
        [
            format!("handy-{SECOND}.opus"),
            format!("handy-{SECOND}-2.opus"),
            format!("handy-{SECOND}-3.opus"),
        ]
    );
    // The next second starts again without a number.
    assert_eq!(
        saved(&history, 1_000, SECOND + 1),
        format!("handy-{}.opus", SECOND + 1)
    );
}

// Criterion 2.
#[test]
fn sixteen_threads_saving_in_the_same_second_get_sixteen_names() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = Arc::new(open(dir.path(), RecordingStorageLimit::Unlimited));
    let start = Arc::new(Barrier::new(16));
    let threads: Vec<_> = (0..16)
        .map(|i| {
            let history = Arc::clone(&history);
            let start = Arc::clone(&start);
            std::thread::spawn(move || {
                let samples = 1_000 + i * 160;
                start.wait();
                (saved(&history, samples, SECOND), samples)
            })
        })
        .collect();
    let saved: BTreeMap<String, usize> = threads
        .into_iter()
        .map(|thread| thread.join().expect("the thread"))
        .collect();

    assert_eq!(saved.len(), 16, "16 different names: {saved:?}");
    for (name, samples) in &saved {
        assert_eq!(length_of(&history, name), *samples, "{name} is whole");
    }
    assert_eq!(files_in(history.recordings_dir()).len(), 16);
}

// Criterion 3.
#[test]
fn both_recordings_left_behind_get_an_entry_each_with_their_own_text() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = chrono::Utc::now().timestamp() - 300;
    let (first, second) = {
        let history = open(dir.path(), RecordingStorageLimit::Unlimited);
        let first = saved(&history, 8_000, at);
        let second = saved(&history, 12_000, at);
        history
            .keep_transcript(&first, "the first")
            .expect("keep the first");
        history
            .keep_transcript(&second, "the second")
            .expect("keep the second");
        (first, second)
    };

    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let made = history
        .keep_recordings_without_entry()
        .expect("keep the recordings");

    let by_name: BTreeMap<String, (String, i64, i64)> = made
        .iter()
        .map(|e| {
            (
                e.file_name.clone(),
                (e.transcription_text.clone(), e.timestamp, e.id),
            )
        })
        .collect();
    assert_eq!(by_name.len(), 2, "{made:?}");
    let (text, time, id) = &by_name[&first];
    assert_eq!((text.as_str(), *time), ("the first", at));
    assert_eq!(plays(&history, *id), 8_000);
    let (text, time, id) = &by_name[&second];
    assert_eq!((text.as_str(), *time), ("the second", at));
    assert_eq!(plays(&history, *id), 12_000);
    assert_eq!(
        files_in(history.recordings_dir()),
        BTreeSet::from([first, second]),
        "the transcripts went with their entries"
    );
}

// Criterion 4.
#[test]
fn the_second_dictation_of_a_second_keeps_its_instruction_and_deleting_leaves_the_other() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let first = saved(&history, 8_000, SECOND);
    let second = saved(&history, 12_000, SECOND);
    let a = save_entry(&history, &first, "the first", None);
    let b = save_entry(
        &history,
        &second,
        "the second",
        Some(SpokenInstruction {
            text: "make it a list".into(),
            samples: tone(4_000),
        }),
    );

    let instruction = spoken_instruction_file_name(&second);
    assert_eq!(instruction, format!("handy-{SECOND}-2-instruction.opus"));
    assert_eq!(
        entry(&history, b.id).spoken_instruction_file.as_deref(),
        Some(instruction.as_str())
    );
    assert_eq!(plays(&history, a.id), 8_000);
    assert_eq!(plays(&history, b.id), 12_000);
    assert_eq!(length_of(&history, &instruction), 4_000);

    danywhere_core::runtime::block_on(history.delete_entry(a.id)).expect("delete the first");
    assert_eq!(
        files_in(history.recordings_dir()),
        BTreeSet::from([second.clone(), instruction.clone()]),
        "all of the second's files stay"
    );
    assert_eq!(plays(&history, b.id), 12_000);
    assert_eq!(length_of(&history, &instruction), 4_000);
}

#[test]
fn deleting_the_second_dictation_leaves_the_first_with_its_instruction() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let first = saved(&history, 8_000, SECOND);
    let a = save_entry(
        &history,
        &first,
        "the first",
        Some(SpokenInstruction {
            text: "translate it".into(),
            samples: tone(2_000),
        }),
    );
    let second = saved(&history, 12_000, SECOND);
    let b = save_entry(
        &history,
        &second,
        "the second",
        Some(SpokenInstruction {
            text: "make it a list".into(),
            samples: tone(4_000),
        }),
    );

    danywhere_core::runtime::block_on(history.delete_entry(b.id)).expect("delete the second");
    let instruction = spoken_instruction_file_name(&first);
    assert_eq!(
        files_in(history.recordings_dir()),
        BTreeSet::from([first.clone(), instruction.clone()])
    );
    assert_eq!(plays(&history, a.id), 8_000);
    assert_eq!(length_of(&history, &instruction), 2_000);
}

// Criterion 5.
#[test]
fn cancelling_one_of_the_two_leaves_the_others_recording_and_transcript() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let first = saved(&history, 8_000, SECOND);
    let second = saved(&history, 12_000, SECOND);
    history
        .keep_transcript(&first, "the first")
        .expect("keep the first");
    history
        .keep_transcript(&second, "the second")
        .expect("keep the second");

    assert!(history.discard_recording(&second));

    assert_eq!(
        files_in(history.recordings_dir()),
        BTreeSet::from([first.clone(), transcript_file_name(&first)])
    );
    assert_eq!(length_of(&history, &first), 8_000);
    assert_eq!(
        std::fs::read_to_string(history.recordings_dir().join(transcript_file_name(&first)))
            .expect("the first's transcript"),
        "the first"
    );
}

// Criterion 6.
#[test]
fn the_storage_limit_removes_the_older_of_the_two_and_only_its_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let instruction = |samples| SpokenInstruction {
        text: "make it a list".into(),
        samples: tone(samples),
    };
    let first = saved(&history, 8_000, SECOND);
    let a = save_entry(&history, &first, "the first", Some(instruction(2_000)));
    let second = saved(&history, 12_000, SECOND);
    let b = save_entry(&history, &second, "the second", Some(instruction(4_000)));
    // Each recording grown to 60 MB (sparse): together past 100 MB.
    for name in [&first, &second] {
        std::fs::OpenOptions::new()
            .write(true)
            .open(history.recordings_dir().join(name))
            .and_then(|file| file.set_len(60_000_000))
            .expect("grow the recording");
    }

    let limited = open(dir.path(), RecordingStorageLimit::Mb100);
    limited.cleanup_old_entries().expect("apply the limit");

    assert!(entry(&limited, a.id).recording_removed);
    assert!(!entry(&limited, b.id).recording_removed);
    assert_eq!(
        files_in(limited.recordings_dir()),
        BTreeSet::from([second.clone(), spoken_instruction_file_name(&second)])
    );
    assert_eq!(
        length_of(&limited, &spoken_instruction_file_name(&second)),
        4_000
    );
}

#[test]
fn an_old_wav_keeps_its_name_when_converted_beside_a_new_recording_of_its_second() {
    let dir = tempfile::tempdir().expect("temp dir");
    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    // From before Opus, not converted yet; and one with a number.
    let wav = format!("handy-{SECOND}.wav");
    crate::recording::save_wav_file(history.recordings_dir().join(&wav), &tone(3_000))
        .expect("write the WAV");
    let old = save_entry(&history, &wav, "the old one", None);
    let numbered_wav = format!("handy-{}-2.wav", SECOND + 7);
    crate::recording::save_wav_file(history.recordings_dir().join(&numbered_wav), &tone(5_000))
        .expect("write the WAV");
    let numbered = save_entry(&history, &numbered_wav, "numbered", None);

    let new = saved(&history, 12_000, SECOND);
    assert_ne!(
        new,
        format!("handy-{SECOND}.opus"),
        "the WAV's name is taken"
    );
    let fresh = save_entry(&history, &new, "the new one", None);

    history.convert_wav_recordings().expect("convert");

    assert_eq!(
        entry(&history, old.id).file_name,
        format!("handy-{SECOND}.opus")
    );
    assert_eq!(
        entry(&history, numbered.id).file_name,
        format!("handy-{}-2.opus", SECOND + 7)
    );
    assert_eq!(entry(&history, fresh.id).file_name, new);
    assert_eq!(plays(&history, old.id), 3_000);
    assert_eq!(plays(&history, numbered.id), 5_000);
    assert_eq!(plays(&history, fresh.id), 12_000);
    assert_eq!(files_in(history.recordings_dir()).len(), 3, "the WAVs went");
}

// Criterion 7.
#[test]
fn a_name_anything_belongs_to_is_not_taken() {
    let stem = format!("handy-{SECOND}");
    for blocker in [
        format!("{stem}.opus"),
        format!("{stem}.wav"),
        format!("{stem}.opus.transcript.txt"),
        format!("{stem}.opus.transcript.txt.partial"),
        format!("{stem}-instruction.opus"),
        format!("{stem}-instruction.opus.partial"),
        format!("{stem}.opus.partial"),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join(&blocker), b"x").expect("the blocker");
        let name = take_recording_name(dir.path(), &stem).expect("a name");
        assert_eq!(name, format!("{stem}-2.opus"), "beside {blocker}");
        assert!(dir.path().join(&name).is_file(), "taken by its file");
    }

    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join(format!("{stem}.opus")), b"x").expect("first");
    std::fs::write(dir.path().join(format!("{stem}-2-instruction.opus")), b"x")
        .expect("the second's instruction");
    assert_eq!(
        take_recording_name(dir.path(), &stem).expect("a name"),
        format!("{stem}-3.opus")
    );
}

#[test]
fn a_transcribed_files_stem_counts_on_too() {
    let dir = tempfile::tempdir().expect("temp dir");
    let first = take_recording_name(dir.path(), "handy-file-1796430000123").expect("first");
    let second = take_recording_name(dir.path(), "handy-file-1796430000123").expect("second");
    assert_eq!(first, "handy-file-1796430000123.opus");
    assert_eq!(second, "handy-file-1796430000123-2.opus");
}

// What-to-build 4.
#[test]
fn an_empty_file_left_by_a_broken_save_gets_no_entry_at_the_next_start() {
    let dir = tempfile::tempdir().expect("temp dir");
    let at = chrono::Utc::now().timestamp() - 300;
    let kept = {
        let history = open(dir.path(), RecordingStorageLimit::Unlimited);
        // A name was taken, then the app ended before the audio came.
        std::fs::File::create(
            history
                .recordings_dir()
                .join(format!("handy-{}.opus", at - 10)),
        )
        .expect("the taken name");
        saved(&history, 8_000, at)
    };

    let history = open(dir.path(), RecordingStorageLimit::Unlimited);
    let made = history
        .keep_recordings_without_entry()
        .expect("keep the recordings");
    let names: Vec<&str> = made.iter().map(|e| e.file_name.as_str()).collect();
    assert_eq!(names, [kept.as_str()], "only the whole recording");
    assert_eq!(
        files_in(history.recordings_dir()),
        BTreeSet::from([kept]),
        "the empty file went"
    );
}

// Criterion 8.
#[test]
fn taking_a_name_beside_twenty_thousand_recordings_is_quick() {
    let dir = tempfile::tempdir().expect("temp dir");
    for i in 0..20_000 {
        std::fs::File::create(dir.path().join(format!("handy-{}.opus", SECOND + i)))
            .expect("a recording");
    }
    let mut times: Vec<std::time::Duration> = (0..100)
        .map(|i| {
            let started = std::time::Instant::now();
            // A second that has a recording already: a number is needed.
            let name = take_recording_name(dir.path(), &format!("handy-{}", SECOND + i * 97))
                .expect("a name");
            let took = started.elapsed();
            assert_ne!(name, format!("handy-{}.opus", SECOND + i * 97));
            took
        })
        .collect();
    times.sort();
    let median = times[50];
    eprintln!("taking a name beside 20,000 recordings: median {median:?}");
    assert!(median < std::time::Duration::from_millis(5), "{median:?}");
}

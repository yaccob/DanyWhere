//! Tests of `latest_dictation`: the last dictation's text as it went in,
//! text pieces included, and the newest one that has a text at all.

use std::sync::Arc;

use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::{EntryTextPiece, EntryTextPieces, TranscribedWith};
use danywhere_core::history_versions::PostProcessed;
use danywhere_core::settings::RecordingStorageLimit;

use super::*;

fn open_history(dir: &std::path::Path) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    )
    .expect("open history")
}

fn saved(history: &HistoryManager, name: &str, spoken: &str, processed: Option<&str>) -> i64 {
    history
        .save_entry(
            name.to_string(),
            spoken.to_string(),
            processed.is_some(),
            processed.map(|text| PostProcessed {
                text: text.to_string(),
                prompt: None,
                prompt_name: None,
                spoken_instruction: false,
                details: Default::default(),
            }),
            TranscribedWith::default(),
        )
        .expect("saved")
        .id
}

fn paragraph() -> EntryTextPieces {
    EntryTextPieces {
        pieces: vec![EntryTextPiece {
            text: "Der Zug fährt um 7:12.".to_string(),
            app: Some("Mail".to_string()),
            taken_at_ms: 1_000,
            piece_id: Some("piece_1".to_string()),
            recording_place: None,
            text_place: None,
            text_checksum: None,
        }],
        spoken_from_ms: 2_000,
        last_text: false,
        after: None,
    }
}

#[test]
fn the_last_dictation_without_post_processing_comes_with_its_text_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus", "und zwei Sätze.", None);
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    let (entry, text) = latest_entry_and_text_in(&history).expect("a dictation");
    assert_eq!(entry.id, id);
    assert_eq!(text, "Der Zug fährt um 7:12.\n\nund zwei Sätze.");
}

#[test]
fn a_post_processed_text_has_its_pieces_in_already() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(
        &history,
        "handy-1797000040.opus",
        "und zwei Sätze.",
        Some("Alles."),
    );
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    assert_eq!(latest_entry_and_text_in(&history).unwrap().1, "Alles.");
}

#[test]
fn an_instruction_alone_that_gave_a_text_is_the_last_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    saved(&history, "handy-1797000030.opus", "davor", None);
    // "Translate that" on a mail added to the text: nothing spoken.
    let id = saved(
        &history,
        "handy-1797000040.opus",
        "",
        Some("Can we move it?"),
    );
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    let (entry, text) = latest_entry_and_text_in(&history).unwrap();
    assert_eq!(entry.id, id);
    assert_eq!(text, "Can we move it?");
}

#[test]
fn a_dictation_that_came_to_no_text_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let before = saved(&history, "handy-1797000030.opus", "davor", None);
    saved(&history, "handy-1797000040.opus", "", None);
    assert_eq!(latest_entry_and_text_in(&history).unwrap().0.id, before);
}

fn saved_with_failure(history: &HistoryManager, name: &str, spoken: &str) -> i64 {
    history
        .save_entry_with_record(
            name.to_string(),
            spoken.to_string(),
            true,
            None,
            TranscribedWith::default(),
            None,
            Some(danywhere_core::dictation_record::DictationRecord {
                post_process_failure: Some("{}".to_string()),
                ..Default::default()
            }),
        )
        .expect("saved")
        .id
}

#[test]
fn after_a_failed_post_processing_only_what_was_spoken_goes_in_and_no_piece_is_used_up() {
    // A piece with "hallo", whose post-processing failed: the notice said
    // "without the pieces", so "Insert Last" puts in "hallo" alone.
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved_with_failure(&history, "handy-1797000040.opus", "hallo");
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    let last = latest_dictation_in(&history).expect("a dictation");
    assert_eq!(last.entry.id, id);
    assert_eq!(last.text, "hallo");
    assert!(!last.pieces_in);
}

#[test]
fn an_instruction_alone_whose_post_processing_failed_is_passed_over() {
    // "Translate that" on a mail added to the text, without a network: the
    // notice said nothing went in and the piece stays collected, so "Insert
    // Last" doesn't put the untranslated mail in.
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let before = saved(&history, "handy-1797000030.opus", "davor", None);
    let id = saved_with_failure(&history, "handy-1797000040.opus", "");
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    let last = latest_dictation_in(&history).expect("a dictation");
    assert_eq!(last.entry.id, before);
    assert!(!last.pieces_in);
}

#[test]
fn a_transcript_corrected_by_hand_keeps_its_pieces_as_the_wand_does() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus", "und zwei Sätz.", None);
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    history
        .save_version(
            id,
            0,
            "und zwei Sätze.",
            danywhere_core::history_versions::SaveVersionMode::Replace,
        )
        .unwrap();
    let last = latest_dictation_in(&history).unwrap();
    assert_eq!(last.text, "Der Zug fährt um 7:12.\n\nund zwei Sätze.");
    assert!(last.pieces_in);
}

#[test]
fn a_post_processed_text_whose_request_carried_the_pieces_has_them_in() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = history
        .save_entry(
            "handy-1797000040.opus".to_string(),
            "und zwei Sätze.".to_string(),
            true,
            Some(PostProcessed {
                text: "Alles.".to_string(),
                prompt: None,
                prompt_name: None,
                spoken_instruction: false,
                details: danywhere_core::history_versions::AiStepDetails::default()
                    .with_text_pieces(1),
            }),
            TranscribedWith::default(),
        )
        .unwrap()
        .id;
    history.record_entry_text_pieces(id, &paragraph()).unwrap();
    let last = latest_dictation_in(&history).unwrap();
    assert_eq!(last.text, "Alles.");
    assert!(last.pieces_in);
}

#[test]
fn a_text_without_pieces_says_none_are_in() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    saved(&history, "handy-1797000040.opus", "hallo", None);
    let last = latest_dictation_in(&history).unwrap();
    assert_eq!(last.text, "hallo");
    assert!(!last.pieces_in);
}

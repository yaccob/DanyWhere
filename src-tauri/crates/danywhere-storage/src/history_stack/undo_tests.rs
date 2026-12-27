//! Tests of a version deleted and taken back in the database: what comes
//! back, what a clearing of the entry, a version made meanwhile and the
//! app's end make of it.

use std::path::Path;
use std::sync::Arc;

use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_clear::{ClearRequest, ClearScope};
use danywhere_core::history_entry::{HistoryEntry, TranscribedWith};
use danywhere_core::history_versions::deleted::DeletedVersion;
use danywhere_core::history_versions::{
    AiStepDetails, PostProcessTarget, PostProcessed, SaveVersionMode, StepProfile,
};
use danywhere_core::settings::RecordingStorageLimit;

use crate::history::HistoryManager;

fn open(dir: &Path) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    )
    .expect("open history")
}

fn processed(text: &str) -> PostProcessed {
    PostProcessed {
        text: text.into(),
        prompt: Some("Fix it".into()),
        prompt_name: Some("Grammar".into()),
        spoken_instruction: true,
        details: AiStepDetails {
            provider: Some("anthropic".into()),
            model: Some("claude-fable-5-2".into()),
            instruction: Some("friendlier".into()),
            profile: Some(StepProfile {
                id: "work".into(),
                name: "Work".into(),
            }),
            took_ms: Some(1200),
            ..Default::default()
        },
    }
}

/// A dictation post-processed: "zebra spoken" and "Quagga written."
fn dictated(history: &HistoryManager) -> i64 {
    history
        .save_entry(
            "handy-1.opus".into(),
            "zebra spoken".into(),
            true,
            Some(processed("Quagga written.")),
            TranscribedWith::default(),
        )
        .expect("save")
        .id
}

pub(super) fn entry(history: &HistoryManager, id: i64) -> Option<HistoryEntry> {
    danywhere_core::runtime::block_on(history.get_entry_by_id(id)).expect("read")
}

fn texts(history: &HistoryManager, id: i64) -> Vec<String> {
    let versions = entry(history, id).expect("the entry").versions;
    versions.into_iter().map(|version| version.text).collect()
}

/// All that History says of the entry.
pub(super) fn whole(history: &HistoryManager, id: i64) -> serde_json::Value {
    serde_json::to_value(entry(history, id).expect("the entry")).unwrap()
}

/// `deleted` on its way through the window, as "Undo" hands it back.
pub(super) fn through_the_window(deleted: DeletedVersion) -> DeletedVersion {
    serde_json::from_str(&serde_json::to_string(&deleted).unwrap()).unwrap()
}

fn delete(
    history: &HistoryManager,
    id: i64,
    index: u32,
    earlier: Option<&DeletedVersion>,
) -> DeletedVersion {
    let done = history.delete_version(id, index, earlier).expect("delete");
    through_the_window(done.deleted)
}

/// The names of the files in `dir` that hold `text`.
fn files_with(dir: &Path, text: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|file| file.path().is_file())
        .filter(|file| {
            let bytes = std::fs::read(file.path()).unwrap();
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        })
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_version_comes_back_with_everything_the_entry_said() {
    for index in [0, 1] {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let id = dictated(&history);
        let before = whole(&history, id);
        let deleted = delete(&history, id, index, None);
        assert_eq!(texts(&history, id).len(), 1);
        assert_ne!(whole(&history, id), before);

        let back = history.restore_version(id, &deleted, None).unwrap();

        assert_eq!(back.expect("there").place, index);
        assert_eq!(whole(&history, id), before, "version {index}");
    }
}

/// The app quit within the ten seconds: the version is gone, its text is in
/// no file, and the entry is whole.
#[test]
fn quitting_meanwhile_leaves_nothing_of_the_version_on_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = dictated(&history);
    assert_ne!(files_with(dir.path(), "Quagga"), Vec::<String>::new());
    delete(&history, id, 1, None);
    assert_eq!(files_with(dir.path(), "Quagga"), Vec::<String>::new());
    drop(history);

    let again = open(dir.path());
    assert_eq!(texts(&again, id), ["zebra spoken"]);
    assert!(again.clearings_waiting().unwrap().is_empty());
    assert_eq!(files_with(dir.path(), "Quagga"), Vec::<String>::new());
}

#[test]
fn a_version_of_an_entry_deleted_meanwhile_brings_nothing_back() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = dictated(&history);
    let deleted = delete(&history, id, 1, None);
    danywhere_core::runtime::block_on(history.delete_entry(id)).unwrap();

    assert!(history
        .restore_version(id, &deleted, None)
        .unwrap()
        .is_none());

    assert!(entry(&history, id).is_none());
    assert_eq!(files_with(dir.path(), "Quagga"), Vec::<String>::new());
}

/// A clearing that is taken back itself: the version finds its entry again.
#[test]
fn a_version_waits_for_its_entry_that_a_clearing_hides() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = dictated(&history);
    let before = whole(&history, id);
    let deleted = delete(&history, id, 0, None);
    let cleared = history
        .hide_for_clearing(&ClearRequest {
            scope: ClearScope::Entries { ids: vec![id] },
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        })
        .unwrap()
        .expect("hidden");
    assert!(history
        .restore_version(id, &deleted, None)
        .unwrap()
        .is_none());
    history.undo_clearing(cleared.batch).unwrap();
    assert!(history
        .restore_version(id, &deleted, None)
        .unwrap()
        .is_some());
    assert_eq!(whole(&history, id), before);
}

#[test]
fn a_version_made_meanwhile_stays_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = dictated(&history);
    let deleted = delete(&history, id, 1, None);
    history
        .store_post_processing(id, PostProcessTarget::OnTop, processed("Okapi newer."))
        .unwrap();
    history
        .save_version(id, 1, "Okapi mine.", SaveVersionMode::New)
        .unwrap();

    let back = history
        .restore_version(id, &deleted, None)
        .unwrap()
        .unwrap();

    assert_eq!(back.place, 1);
    assert_eq!(
        texts(&history, id),
        [
            "zebra spoken",
            "Quagga written.",
            "Okapi newer.",
            "Okapi mine."
        ]
    );
    assert_eq!(
        back.entry.post_processed_text.as_deref(),
        Some("Okapi newer.")
    );
    assert!(back.entry.post_process_requested);
}

#[test]
fn two_versions_deleted_come_back_in_either_order() {
    for first_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let id = dictated(&history);
        history
            .save_version(id, 1, "Mine.", SaveVersionMode::New)
            .unwrap();
        let before = whole(&history, id);
        let first = delete(&history, id, 1, None);
        let second = delete(&history, id, 1, Some(&first));
        assert_eq!(texts(&history, id), ["zebra spoken"]);
        let order = match first_first {
            true => [&first, &second],
            false => [&second, &first],
        };
        for deleted in order {
            assert!(history
                .restore_version(id, deleted, None)
                .unwrap()
                .is_some());
        }
        let after = whole(&history, id);
        assert_eq!(after["versions"], before["versions"], "{first_first}");
        assert_eq!(after["post_processed_text"], before["post_processed_text"]);
        assert_eq!(after["post_process_requested"], true);
    }
}

/// The latest post-processing deleted as well: "Undo" of the one deleted
/// before it doesn't write its text back.
#[test]
fn undo_of_one_writes_nothing_of_another_that_stays_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = dictated(&history);
    history
        .store_post_processing(id, PostProcessTarget::OnTop, processed("Okapi newer."))
        .unwrap();
    let before = whole(&history, id);
    let first = delete(&history, id, 1, None);
    let latest = delete(&history, id, 1, Some(&first));

    let back = history.restore_version(id, &first, None).unwrap().unwrap();

    assert_eq!(texts(&history, id), ["zebra spoken", "Quagga written."]);
    assert_eq!(back.entry.post_processed_text, None);
    assert_eq!(files_with(dir.path(), "Okapi"), Vec::<String>::new());
    // And back it is the latest again.
    history.restore_version(id, &latest, None).unwrap().unwrap();
    assert_eq!(whole(&history, id)["versions"], before["versions"]);
    assert_eq!(
        whole(&history, id)["post_processed_text"],
        before["post_processed_text"]
    );
}

/// An entry that didn't count as post-processed: neither the deleting of
/// one post-processing beside another nor its "Undo" makes it one, or
/// transcribing it again would send it to a language model.
#[test]
fn neither_deleting_nor_undo_makes_an_entry_count_as_post_processed() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = history
        .save_entry(
            "handy-1.opus".into(),
            "zebra spoken".into(),
            false,
            Some(processed("Quagga written.")),
            TranscribedWith::default(),
        )
        .expect("save")
        .id;
    let mark = |history: &HistoryManager| entry(history, id).unwrap().post_process_requested;
    history
        .store_post_processing(id, PostProcessTarget::OnTop, processed("Okapi newer."))
        .unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("history.db")).unwrap();
    conn.execute(
        "UPDATE transcription_history SET post_process_requested = 0",
        [],
    )
    .unwrap();
    let first = delete(&history, id, 1, None);
    assert!(!mark(&history), "one of two deleted");
    let second = delete(&history, id, 1, Some(&first));
    assert!(!mark(&history), "both deleted");
    history.restore_version(id, &first, None).unwrap().unwrap();
    assert!(!mark(&history), "one back");
    history.restore_version(id, &second, None).unwrap().unwrap();
    assert!(!mark(&history), "both back");
}

/// A dictation that asked for no post-processing, and the wand of the model
/// on this computer that found nothing to change while a version was gone:
/// the stack is as the deleting left it, yet the wand's mark stays the
/// wand's, not what the dictation itself asked for (History's line "Sent").
#[test]
fn the_wand_meanwhile_is_not_taken_for_what_the_dictation_asked() {
    let dir = tempfile::tempdir().unwrap();
    let history = open(dir.path());
    let id = history
        .save_entry(
            "handy-1.opus".into(),
            "zebra spoken".into(),
            false,
            None,
            TranscribedWith::default(),
        )
        .expect("save")
        .id;
    history
        .save_version(id, 0, "Mine.", SaveVersionMode::New)
        .unwrap();
    let deleted = delete(&history, id, 1, None);
    let mut same = processed("zebra spoken");
    same.details.provider = Some(danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID.into());
    history
        .store_post_processing(id, PostProcessTarget::OnTop, same)
        .unwrap();

    let back = history
        .restore_version(id, &deleted, None)
        .unwrap()
        .unwrap()
        .entry;

    assert_eq!(texts(&history, id), ["zebra spoken", "Mine."]);
    assert!(back.post_process_requested);
    assert_eq!(back.own_post_process_requested, Some(false));
}

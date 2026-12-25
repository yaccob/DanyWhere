//! A version, or a whole entry, brought back with "Undo" in the moment in
//! which an entry its request took along is being deleted for good.

use danywhere_core::history_versions::deleted::DeletedVersion;

use super::*;

const SECRET: &str = "zebra-quartz-of-the-older-one";

/// A History of an entry that says [`SECRET`] and a newer one whose
/// improvement took it along as context; the two ids.
fn with_context(dir: &Path) -> (Arc<HistoryManager>, i64, i64) {
    let history = Arc::new(open(dir));
    let old = save(&history, "handy-old.opus").unwrap();
    let newer = save(&history, "handy-new.opus").unwrap();
    let conn = history.connection_for_a_test().unwrap();
    for (id, versions) in [
        (
            old,
            serde_json::json!({ "stack": [{ "text": SECRET, "steps": [{ "by": "transcription" }] }] }),
        ),
        (
            newer,
            serde_json::json!({ "stack": [
                { "text": "newer", "steps": [{ "by": "transcription" }] },
                { "text": "newer, improved", "steps": [{ "by": "ai", "request": {
                    "system": format!("Rules\n<earlier number=\"1\">\n{SECRET}\n</earlier>"),
                    "user": "newer",
                    "context_entry_ids": [old]
                }}]},
            ]}),
        ),
    ] {
        conn.execute(
            "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
            params![versions.to_string(), id],
        )
        .unwrap();
    }
    drop(conn);
    (history, old, newer)
}

/// The versions the entry has in History, as they are stored.
fn stored(history: &HistoryManager, id: i64) -> String {
    let conn = history.get_connection().unwrap();
    conn.query_row(
        "SELECT versions FROM transcription_history WHERE id = ?1",
        [id],
        |row| row.get(0),
    )
    .unwrap()
}

/// Hides the entry, as its trash can does; the clearing's number.
fn hidden(history: &HistoryManager, id: i64) -> i64 {
    hide_entry(history, id);
    *history.clearings_waiting().unwrap().last().unwrap()
}

fn improvement_deleted(history: &HistoryManager, id: i64) -> DeletedVersion {
    let gone = history.delete_version(id, 1, None).unwrap().deleted;
    assert!(serde_json::to_string(&gone).unwrap().contains(SECRET));
    assert!(!stored(history, id).contains(SECRET));
    gone
}

/// Has `back` asked for while the step that deletes the entry `old` for good
/// holds the database; what it came to.
fn while_deleted<T: Send + 'static>(
    history: &Arc<HistoryManager>,
    old: i64,
    back: impl FnOnce(&HistoryManager) -> Result<T> + Send + 'static,
) -> T {
    let batch = hidden(history, old);
    write_while_held(
        history.clone(),
        move |history| {
            assert_eq!(history.finish_clearing(batch).unwrap().deleted, 1);
        },
        back,
    )
    .unwrap()
}

/// "Undo" is asked for while the clearing's step holds the database, waits
/// for it and stores after it: without the text that step has just deleted.
#[test]
fn a_version_that_waits_for_a_deletion_brings_nothing_of_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let (history, old, newer) = with_context(dir.path());
    let gone = improvement_deleted(&history, newer);
    let back = while_deleted(&history, old, move |history| {
        history.restore_version(newer, &gone, Some(&gone))
    });
    assert_eq!(back.unwrap().place, 1);
    let stored = stored(&history, newer);
    assert!(stored.contains("newer, improved"));
    assert!(!stored.contains(SECRET), "the deleted text is back");
}

/// The same for a version of an entry that was itself in the bin meanwhile.
#[test]
fn a_version_of_an_entry_back_from_the_bin_that_waits_brings_nothing_back() {
    let dir = tempfile::tempdir().unwrap();
    let (history, old, newer) = with_context(dir.path());
    let gone = improvement_deleted(&history, newer);
    let bin = hidden(&history, newer);
    assert_eq!(history.undo_clearing(bin).unwrap(), [newer]);
    let back = while_deleted(&history, old, move |history| {
        history.restore_version(newer, &gone, Some(&gone))
    });
    assert_eq!(back.unwrap().place, 1);
    let stored = stored(&history, newer);
    assert!(stored.contains("newer, improved"));
    assert!(!stored.contains(SECRET), "the deleted text is back");
}

/// The whole entry waits for the step as well, and comes back without the
/// text its improvement had taken along.
#[test]
fn an_entry_that_waits_for_a_deletion_brings_nothing_of_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let (history, old, newer) = with_context(dir.path());
    let bin = hidden(&history, newer);
    let back = while_deleted(&history, old, move |history| history.undo_clearing(bin));
    assert_eq!(back, [newer]);
    let stored = stored(&history, newer);
    assert!(stored.contains("newer, improved"));
    assert!(!stored.contains(SECRET), "the deleted text is back");
}

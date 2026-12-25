//! A version brought back with "Undo" in the moment in which an entry its
//! request took along is being deleted for good.

use super::*;

/// "Undo" is asked for while the clearing's step holds the database, waits
/// for it and stores after it: without the text that step has just deleted.
#[test]
fn a_version_that_waits_for_a_deletion_brings_nothing_of_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    let old = save(&history, "handy-old.opus").unwrap();
    let newer = save(&history, "handy-new.opus").unwrap();
    let secret = "zebra-quartz-of-the-older-one";
    let versions = serde_json::json!({ "stack": [
        { "text": "newer", "steps": [{ "by": "transcription" }] },
        { "text": "newer, improved", "steps": [{ "by": "ai", "request": {
            "system": format!("Rules\n<earlier number=\"1\">\n{secret}\n</earlier>"),
            "user": "newer",
            "context_entry_ids": [old]
        }}]},
    ]});
    let stored = |id: i64| -> String {
        let conn = history.get_connection().unwrap();
        conn.query_row(
            "SELECT versions FROM transcription_history WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    let conn = history.connection_for_a_test().unwrap();
    for (id, versions) in [
        (
            old,
            serde_json::json!({ "stack": [{ "text": secret, "steps": [{ "by": "transcription" }] }] }),
        ),
        (newer, versions),
    ] {
        conn.execute(
            "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
            params![versions.to_string(), id],
        )
        .unwrap();
    }
    drop(conn);
    let gone = history.delete_version(newer, 1, None).unwrap().deleted;
    assert!(serde_json::to_string(&gone).unwrap().contains(secret));
    hide_entry(&history, old);
    let batch = history.clearings_waiting().unwrap()[0];
    let back = write_while_held(
        history.clone(),
        move |history| {
            assert_eq!(history.finish_clearing(batch).unwrap().deleted, 1);
        },
        move |history| history.restore_version(newer, &gone),
    );
    assert_eq!(back.unwrap().unwrap().place, 1);
    let stored = stored(newer);
    assert!(stored.contains("newer, improved"));
    assert!(!stored.contains(secret), "the deleted text is back");
}

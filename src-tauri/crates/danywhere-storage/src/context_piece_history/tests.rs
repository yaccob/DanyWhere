//! Tests of `context_piece_history`: an entry's pieces in History, kept
//! once however many entries name them, and gone with the last of those.

use std::path::Path;
use std::sync::Arc;

use danywhere_core::collected_context::ContextPiece;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::TranscribedWith;
use danywhere_core::settings::RecordingStorageLimit;
use rusqlite::Connection;

use super::*;

fn open_history(dir: &Path, limit: RecordingStorageLimit) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(move || limit),
    )
    .expect("open history")
}

/// A dictation's entry, with its recording `file_name`.
fn saved(history: &HistoryManager, file_name: &str) -> i64 {
    history
        .save_entry(
            file_name.to_string(),
            "wir sehen uns am Kai".to_string(),
            true,
            None,
            TranscribedWith::default(),
        )
        .expect("saved")
        .id
}

/// Entry `id` as History reads it.
fn entry(history: &HistoryManager, id: i64) -> danywhere_core::history_entry::HistoryEntry {
    let conn = history.get_connection().expect("open");
    HistoryManager::entry_with_conn(&conn, id).expect("the entry")
}

fn piece(text: &str, app: Option<&str>) -> ContextPiece {
    ContextPiece {
        text: text.to_string(),
        app: app.map(str::to_string),
    }
}

/// Texts that must come back exactly as they went in.
fn awkward_pieces() -> Vec<ContextPiece> {
    vec![
        piece(
            "Ankunft 7:12 auf Gleis 3\r\nAbfahrt 7:30  ",
            Some("Bahnplaner"),
        ),
        piece("  <piece>nicht schließen</piece> ${output} \u{0}null", None),
        piece("Grüße aus Łódź 🌊\u{200d}\u{2028}Ende", Some("")),
        piece(
            "Ankunft 7:12 auf Gleis 3\r\nAbfahrt 7:30  ",
            Some("Notizzettel"),
        ),
    ]
}

/// The rows of the pieces' texts in `history`'s database.
fn texts_kept(dir: &Path) -> i64 {
    let conn = Connection::open(dir.join("history.db")).expect("open");
    conn.query_row("SELECT COUNT(*) FROM context_piece_texts", [], |row| {
        row.get(0)
    })
    .expect("count the texts")
}

/// Whether `marker` is anywhere in the database's file.
fn in_the_file(dir: &Path, marker: &str) -> bool {
    let conn = Connection::open(dir.join("history.db")).expect("open");
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")
        .expect("vacuum");
    drop(conn);
    let bytes = std::fs::read(dir.join("history.db")).expect("read");
    bytes
        .windows(marker.len())
        .any(|window| window == marker.as_bytes())
}

#[test]
fn an_entry_gives_back_its_pieces_in_order_and_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path(), RecordingStorageLimit::Unlimited);
    let first = saved(&history, "handy-1795300001.opus");
    let second = saved(&history, "handy-1795300002.opus");
    let none = saved(&history, "handy-1795300003.opus");
    history
        .record_entry_pieces(first, &awkward_pieces())
        .expect("recorded");
    let mut reversed = awkward_pieces();
    reversed.reverse();
    history
        .record_entry_pieces(second, &reversed)
        .expect("recorded");
    assert_eq!(history.entry_pieces(first).unwrap(), awkward_pieces());
    assert_eq!(history.entry_pieces(second).unwrap(), reversed);
    assert_eq!(history.entry_pieces(none).unwrap(), Vec::new());
    // The same text twice is kept once.
    assert_eq!(texts_kept(dir.path()), 3);
    // Nothing recorded keeps nothing, and an entry's pieces aren't added to.
    history.record_entry_pieces(none, &[]).expect("nothing");
    assert_eq!(history.entry_pieces(none).unwrap(), Vec::new());
}

#[test]
fn the_entry_as_it_is_read_and_sent_to_the_window_stays_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path(), RecordingStorageLimit::Unlimited);
    let id = saved(&history, "handy-1795300001.opus");
    let before = serde_json::to_value(entry(&history, id)).unwrap();
    history
        .record_entry_pieces(id, &awkward_pieces())
        .expect("recorded");
    let after = serde_json::to_value(entry(&history, id)).unwrap();
    assert_eq!(after, before);
    assert_eq!(history.entry_pieces(id).unwrap(), awkward_pieces());
}

/// The database's size in bytes, as SQLite counts its pages.
fn database_bytes(dir: &Path) -> i64 {
    let conn = Connection::open(dir.join("history.db")).expect("open");
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    let size: i64 = conn
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    pages * size
}

/// Three pieces of 100,000 characters each, told apart by `marker`.
fn long_pieces(marker: &str) -> Vec<ContextPiece> {
    ["Wattenmeer", "Leuchtturm", "Gezeitenkalender"]
        .iter()
        .map(|word| {
            let mut text = format!("{marker}-{word} ");
            while text.chars().count() < 100_000 {
                text.push_str("Ebbe und Flut wechseln zweimal am Tag. ");
            }
            let text: String = text.chars().take(100_000).collect();
            piece(&text, Some("Gezeitenatlas"))
        })
        .collect()
}

#[test]
fn two_hundred_entries_with_the_same_three_long_pieces_keep_their_texts_once() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path(), RecordingStorageLimit::Unlimited);
    let ids: Vec<i64> = (0..200)
        .map(|n| saved(&history, &format!("handy-{}.opus", 1_795_300_000 + n)))
        .collect();
    let before = database_bytes(dir.path());
    let pieces = long_pieces("Seezeichen");
    for id in &ids {
        history.record_entry_pieces(*id, &pieces).expect("recorded");
    }
    let grown = database_bytes(dir.path()) - before;
    println!("200 entries with the same three pieces of 100,000 characters: +{grown} bytes");
    assert!(grown < 1_000_000, "grew by {grown} bytes");
    assert_eq!(texts_kept(dir.path()), 3);
    for id in [ids[0], ids[199]] {
        assert_eq!(history.entry_pieces(id).unwrap(), pieces);
    }
}

/// History with three entries that name the same pieces, marked with
/// `marker`, and an entry without any.
fn three_naming(dir: &Path, marker: &str) -> (HistoryManager, Vec<i64>) {
    let history = open_history(dir, RecordingStorageLimit::Unlimited);
    let ids: Vec<i64> = (0..3)
        .map(|n| saved(&history, &format!("handy-{}.opus", 1_795_301_000 + n)))
        .collect();
    saved(&history, "handy-1795301009.opus");
    let pieces = long_pieces(marker);
    for id in &ids {
        history
            .record_entry_pieces(*id, &pieces[..2])
            .expect("recorded");
    }
    (history, ids)
}

#[test]
fn deleted_by_hand_the_texts_go_with_the_last_entry_that_names_them() {
    let dir = tempfile::tempdir().unwrap();
    let (history, ids) = three_naming(dir.path(), "Priel");
    for id in &ids[..2] {
        danywhere_core::runtime::block_on(history.delete_entry(*id)).expect("deleted");
        assert_eq!(texts_kept(dir.path()), 2);
    }
    assert_eq!(
        history.entry_pieces(ids[2]).unwrap(),
        long_pieces("Priel")[..2]
    );
    danywhere_core::runtime::block_on(history.delete_entry(ids[2])).expect("deleted");
    assert_eq!(texts_kept(dir.path()), 0);
    assert!(!in_the_file(dir.path(), "Priel-Wattenmeer"));
    assert!(history.entry_pieces(ids[2]).unwrap().is_empty());
}

#[test]
fn deleted_all_at_once_the_texts_go_too() {
    let dir = tempfile::tempdir().unwrap();
    let (_history, _ids) = three_naming(dir.path(), "Buhne");
    let conn = Connection::open(dir.path().join("history.db")).unwrap();
    conn.execute("DELETE FROM transcription_history", [])
        .expect("all deleted");
    drop(conn);
    assert_eq!(texts_kept(dir.path()), 0);
    assert!(!in_the_file(dir.path(), "Buhne-Wattenmeer"));
}

#[test]
fn the_storage_limit_takes_recordings_and_leaves_the_entries_their_pieces() {
    // The storage limit deletes recordings, never an entry: the entry
    // keeps its pieces until it goes itself.
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path(), RecordingStorageLimit::Mb100);
    let older = saved(&history, "handy-1795302001.opus");
    let newer = saved(&history, "handy-1795302002.opus");
    for (id, name) in [
        (older, "handy-1795302001.opus"),
        (newer, "handy-1795302002.opus"),
    ] {
        let file = std::fs::File::create(history.recordings_dir().join(name)).unwrap();
        file.set_len(60_000_000).unwrap();
        history
            .record_entry_pieces(id, &long_pieces("Deich")[..1])
            .expect("recorded");
    }
    history.cleanup_old_entries().expect("cleaned up");
    assert!(entry(&history, older).recording_removed);
    assert_eq!(
        history.entry_pieces(older).unwrap(),
        long_pieces("Deich")[..1]
    );
    danywhere_core::runtime::block_on(history.delete_entry(older)).unwrap();
    assert_eq!(texts_kept(dir.path()), 1);
    danywhere_core::runtime::block_on(history.delete_entry(newer)).unwrap();
    assert_eq!(texts_kept(dir.path()), 0);
}

#[test]
fn a_database_opened_again_keeps_its_pieces_and_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let history = open_history(dir.path(), RecordingStorageLimit::Unlimited);
        let id = saved(&history, "handy-1795303001.opus");
        history
            .record_entry_pieces(id, &awkward_pieces())
            .expect("recorded");
        id
    };
    let conn = Connection::open(dir.path().join("history.db")).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    // No migration: a released build that doesn't know the pieces opens it.
    assert_eq!(version, 4);
    drop(conn);
    let history = open_history(dir.path(), RecordingStorageLimit::Unlimited);
    assert_eq!(history.entry_pieces(id).unwrap(), awkward_pieces());
}

#[test]
fn an_older_build_that_deletes_an_entry_takes_its_pieces_along() {
    // A build from before the pieces knows only the entries' table; its
    // deletes still take an entry's pieces, and their texts with the last.
    let dir = tempfile::tempdir().unwrap();
    let (_history, ids) = three_naming(dir.path(), "Sandbank");
    let conn = Connection::open(dir.path().join("history.db")).unwrap();
    for id in &ids {
        conn.execute("DELETE FROM transcription_history WHERE id = ?1", [id])
            .unwrap();
    }
    let named: i64 = conn
        .query_row("SELECT COUNT(*) FROM entry_context_pieces", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(named, 0);
    drop(conn);
    assert_eq!(texts_kept(dir.path()), 0);
}

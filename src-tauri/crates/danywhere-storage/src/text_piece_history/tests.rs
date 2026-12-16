//! Tests of `text_piece_history`: an entry's text pieces in History, apart
//! from its transcript, and gone with the entry however it goes.

use std::path::Path;
use std::sync::Arc;

use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::TranscribedWith;
use danywhere_core::settings::RecordingStorageLimit;
use rusqlite::Connection;

use super::*;

fn open_history(dir: &Path) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    )
    .expect("open history")
}

fn saved(history: &HistoryManager, file_name: &str) -> i64 {
    history
        .save_entry(
            file_name.to_string(),
            "und zwei Sätze dazu".to_string(),
            false,
            None,
            TranscribedWith::default(),
        )
        .expect("saved")
        .id
}

fn pieces() -> EntryTextPieces {
    EntryTextPieces {
        pieces: vec![
            EntryTextPiece {
                text: "Liebe Frau Berger,\r\n  danke für Ihre Mail. ".to_string(),
                app: Some("Mail \"Posteingang\"".to_string()),
                taken_at_ms: 1_797_000_000_000,
                piece_id: Some("piece_1797000000000".to_string()),
                recording_place: None,
                text_place: None,
                text_checksum: None,
            },
            EntryTextPiece {
                text: "Grüße aus Łódź 🌊".to_string(),
                app: None,
                taken_at_ms: 1_797_000_030_000,
                piece_id: Some("piece_1797000030000".to_string()),
                recording_place: Some(20_000),
                text_place: Some(19),
                text_checksum: Some(-4_051_271_356_512_337_163),
            },
        ],
        spoken_from_ms: 1_797_000_010_000,
    }
}

#[test]
fn an_entrys_text_pieces_come_back_as_they_went_in_and_the_transcript_stays() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    let other = saved(&history, "handy-1797000050.opus");
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    assert_eq!(history.entry_text_pieces(id).unwrap(), pieces());
    assert_eq!(
        history.entry_text_pieces(other).unwrap(),
        EntryTextPieces::default()
    );
    let conn = history.get_connection().unwrap();
    let entry = HistoryManager::entry_with_conn(&conn, id).expect("the entry");
    assert_eq!(entry.transcription_text, "und zwei Sätze dazu");
    // The text as the dictation put it in: the short piece after an open
    // sentence stays in it (`context_collection::join_parts`).
    assert_eq!(
        pieces().text_with("und zwei Sätze dazu"),
        "Liebe Frau Berger,\r\n  danke für Ihre Mail.\n\nund zwei Sätze dazu Grüße aus Łódź 🌊"
    );
}

#[test]
fn an_entry_without_text_pieces_asks_nothing_and_keeps_none() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    history
        .record_entry_text_pieces(id, &EntryTextPieces::default())
        .unwrap();
    let conn = history.get_connection().unwrap();
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM entry_text_pieces", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(rows, 0);
}

#[test]
fn the_pieces_go_with_their_entry_also_when_an_older_build_deletes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = {
        let history = open_history(dir.path());
        let first = saved(&history, "handy-1797000040.opus");
        let second = saved(&history, "handy-1797000050.opus");
        history.record_entry_text_pieces(first, &pieces()).unwrap();
        history.record_entry_text_pieces(second, &pieces()).unwrap();
        danywhere_core::runtime::block_on(history.delete_entry(first)).expect("deleted");
        (first, second)
    };
    let conn = Connection::open(dir.path().join("history.db")).unwrap();
    // No migration: a released build that doesn't know them opens it.
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 4);
    // A build that knows only the entries' table deletes the second.
    conn.execute("DELETE FROM transcription_history WHERE id = ?1", [second])
        .unwrap();
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM entry_text_pieces", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(rows, 0, "entry {first} and {second} took theirs along");
}

#[test]
fn a_table_made_before_its_ids_and_places_gets_them_and_keeps_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let history = open_history(dir.path());
        saved(&history, "handy-1797000040.opus")
    };
    // The table as the first build that kept text pieces made it.
    {
        let conn = Connection::open(dir.path().join("history.db")).unwrap();
        conn.execute_batch(
            "DROP TABLE entry_text_pieces;
             CREATE TABLE entry_text_pieces (
                 entry_id INTEGER NOT NULL,
                 position INTEGER NOT NULL,
                 text TEXT NOT NULL,
                 app TEXT,
                 taken_at_ms INTEGER NOT NULL,
                 spoken_from_ms INTEGER NOT NULL,
                 PRIMARY KEY (entry_id, position)
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entry_text_pieces VALUES (?1, 0, 'Absatz', 'Pages', 5, 10)",
            [id],
        )
        .unwrap();
    }
    let history = open_history(dir.path());
    let kept = history.entry_text_pieces(id).unwrap();
    assert_eq!(kept.pieces.len(), 1);
    assert_eq!(kept.pieces[0].text, "Absatz");
    assert_eq!(kept.pieces[0].piece_id, None);
    assert_eq!(kept.pieces[0].recording_place, None);
    assert_eq!(kept.pieces[0].text_place, None);
    // And keeps what new rows carry.
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    assert_eq!(history.entry_text_pieces(id).unwrap(), pieces());
}

#[test]
fn a_transcription_again_post_processed_with_pieces_counts_them_on_its_step() {
    // The redo for the application in front's profile stores its result
    // through `update_transcription`, which derives the stack anew: its AI
    // step then says how many pieces its request carried, for "Sent".
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    history
        .update_transcription(
            id,
            "neu gehört".to_string(),
            Some("Neu.".to_string()),
            None,
            TranscribedWith::default(),
            true,
        )
        .unwrap();
    let entry = history.count_text_pieces_on_top(id, 2).unwrap();
    let top = entry.versions.last().unwrap();
    assert_eq!(top.text, "Neu.");
    let ai: Vec<u32> = top
        .steps
        .iter()
        .filter(|step| step.by == danywhere_core::history_versions::VersionAuthor::Ai)
        .map(|step| step.text_pieces)
        .collect();
    assert_eq!(ai, [2]);
    // Read again from the database, the same.
    let again = HistoryManager::entry_with_conn(&history.get_connection().unwrap(), id).unwrap();
    assert_eq!(again.versions, entry.versions);
}

#[test]
fn counting_pieces_on_a_top_without_an_ai_step_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    let before = HistoryManager::entry_with_conn(&history.get_connection().unwrap(), id).unwrap();
    let after = history.count_text_pieces_on_top(id, 2).unwrap();
    assert_eq!(after.versions, before.versions);
}

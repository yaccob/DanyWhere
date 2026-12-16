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
        spoken_parts: Vec::new(),
        pieces: vec![
            EntryTextPiece {
                text: "Liebe Frau Berger,\r\n  danke für Ihre Mail. ".to_string(),
                app: Some("Mail \"Posteingang\"".to_string()),
                taken_at_ms: 1_797_000_000_000,
                piece_id: Some("piece_1797000000000".to_string()),
                recording_place: None,
            },
            EntryTextPiece {
                text: "Grüße aus Łódź 🌊".to_string(),
                app: None,
                taken_at_ms: 1_797_000_030_000,
                piece_id: Some("piece_1797000030000".to_string()),
                recording_place: Some(20_000),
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
    // And keeps what new rows carry.
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    assert_eq!(history.entry_text_pieces(id).unwrap(), pieces());
}

#[test]
fn a_page_of_entries_and_one_entry_show_each_part_with_where_it_came_from() {
    use danywhere_core::history_entry::EntryPart;
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    let other = saved(&history, "handy-1797000050.opus");
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    let expected = vec![
        EntryPart {
            spoken: false,
            app: Some("Mail \"Posteingang\"".to_string()),
            text: "Liebe Frau Berger,\r\n  danke für Ihre Mail.".to_string(),
        },
        EntryPart {
            spoken: true,
            app: None,
            text: "und zwei Sätze dazu".to_string(),
        },
        EntryPart {
            spoken: false,
            app: None,
            text: "Grüße aus Łódź 🌊".to_string(),
        },
    ];
    let page = danywhere_core::runtime::block_on(history.get_history_entries(None, Some(10)))
        .expect("a page");
    let parts_of = |wanted: i64| {
        page.entries
            .iter()
            .find(|entry| entry.id == wanted)
            .expect("on the page")
            .text_parts
            .clone()
    };
    assert_eq!(parts_of(id), expected);
    assert!(parts_of(other).is_empty());
    let one = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .expect("read")
        .expect("the entry");
    assert_eq!(one.text_parts, expected);
}

/// The parts an `Updated` event for entry `id` among `events` carries.
fn told_parts(events: &[danywhere_core::events::CoreEvent], id: i64) -> Option<usize> {
    events.iter().rev().find_map(|event| match event {
        danywhere_core::events::CoreEvent::History(
            danywhere_core::events::HistoryChange::Updated { entry },
        ) if entry.id == id => Some(entry.text_parts.len()),
        _ => None,
    })
}

#[test]
fn storing_the_pieces_tells_the_window_and_every_change_s_event_carries_the_parts() {
    let dir = tempfile::tempdir().unwrap();
    let sink = Arc::new(RecordingSink::default());
    let history = HistoryManager::open(
        dir.path(),
        sink.clone(),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    )
    .expect("open history");
    let id = saved(&history, "handy-1797000040.opus");
    sink.take();
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    assert_eq!(told_parts(&sink.take(), id), Some(3));
    // A change told later, such as a new version on top, keeps them.
    let entry = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .unwrap()
        .unwrap();
    let mut without = entry.clone();
    without.text_parts.clear();
    history.emit_entry(&without);
    assert_eq!(told_parts(&sink.take(), id), Some(3));
}

#[test]
fn what_was_spoken_in_parts_comes_back_and_goes_with_its_entry() {
    use danywhere_core::context_collection::SpokenPart;
    let dir = tempfile::tempdir().unwrap();
    let history = open_history(dir.path());
    let id = saved(&history, "handy-1797000040.opus");
    let parts = vec![
        SpokenPart {
            text: "und zwei".to_string(),
            from_ms: 1_797_000_010_000,
        },
        SpokenPart {
            text: "Sätze dazu".to_string(),
            from_ms: 1_797_000_030_000,
        },
    ];
    let kept = pieces().with_spoken_parts(&parts);
    history.record_entry_text_pieces(id, &kept).unwrap();
    let read = history.entry_text_pieces(id).unwrap();
    assert_eq!(read.spoken_parts, parts);
    assert_eq!(read, kept);
    // The second piece, pressed at 30 s, stands between the two parts.
    let one = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .unwrap()
        .unwrap();
    let texts: Vec<&str> = one
        .text_parts
        .iter()
        .map(|part| part.text.as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "Liebe Frau Berger,\r\n  danke für Ihre Mail.",
            "und zwei",
            "Grüße aus Łódź 🌊",
            "Sätze dazu"
        ]
    );
    // Stored again without parts, none are left.
    history.record_entry_text_pieces(id, &pieces()).unwrap();
    assert!(history
        .entry_text_pieces(id)
        .unwrap()
        .spoken_parts
        .is_empty());
    // And they go with their entry.
    history.record_entry_text_pieces(id, &kept).unwrap();
    let conn = history.get_connection().unwrap();
    conn.execute("DELETE FROM transcription_history WHERE id = ?1", [id])
        .unwrap();
    let left: i64 = conn
        .query_row("SELECT COUNT(*) FROM entry_spoken_parts", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

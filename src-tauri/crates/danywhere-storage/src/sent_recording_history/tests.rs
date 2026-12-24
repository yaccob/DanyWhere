//! Each way a stack changes, for each kind of server that got the
//! recording: the statement stays with the entry.

use rusqlite::{params, Connection};

use super::*;
use crate::history::HistoryManager;
use crate::history_stack::{
    add_transcription_with_conn, delete_version_with_conn, move_version_with_conn,
    save_version_with_conn, store_post_processing_with_conn,
};
use danywhere_core::history_entry::{HistoryEntry, TranscribedWith};
use danywhere_core::history_versions::tests::{deep_column, texts};
use danywhere_core::history_versions::{
    AiStepDetails, NewTranscription, PostProcessTarget, PostProcessed, SaveVersionMode, ServerPart,
    StackColumns, StepServer, VersionStep,
};

/// DanyWhere's service, a DanyWhere server of one's own and a Sharplight
/// server of one's own, by the names their operators gave them.
const SERVERS: [&str; 3] = ["DanyWhere", "trooper-frankfurt", "sharplight-büro"];

/// A time after the entries' (made at second 1).
const LATER: i64 = 1_800_000_000_000;

fn database() -> Connection {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    HistoryManager::apply_migrations(&mut conn).expect("migrate");
    conn
}

fn insert(conn: &Connection, transcription: &str) -> i64 {
    conn.execute(
        "INSERT INTO transcription_history (
            file_name, timestamp, saved, title, transcription_text, post_process_requested
        ) VALUES ('handy-1.opus', 1, 0, 't', ?1, 0)",
        params![transcription],
    )
    .expect("insert entry");
    conn.last_insert_rowid()
}

fn get(conn: &Connection, id: i64) -> HistoryEntry {
    HistoryManager::entry_with_conn(conn, id).expect("entry exists")
}

fn column(conn: &Connection, id: i64, name: &str) -> Option<String> {
    conn.query_row(
        &format!("SELECT {name} FROM transcription_history WHERE id = ?1"),
        params![id],
        |row| row.get(0),
    )
    .expect("read column")
}

fn kept(name: &str, at: i64) -> RecordingServer {
    RecordingServer {
        name: Some(name.to_string()),
        at: Some(at),
        unsure: false,
    }
}

/// "Transcribe Again" with `text`, which `server` wrote (`None`: this
/// computer, with no server set).
fn again(text: &str, server: Option<StepServer>) -> NewTranscription {
    NewTranscription {
        text: text.into(),
        server,
        ..Default::default()
    }
}

fn wrote(name: &str) -> Option<StepServer> {
    Some(StepServer::ran(Some(name.to_string())))
}

#[test]
fn deleting_the_version_a_server_wrote_keeps_that_it_got_the_recording() {
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");
        add_transcription_with_conn(&conn, id, again("new words", wrote(name)), LATER)
            .expect("transcribe again");

        let entry = delete_version_with_conn(&conn, id, 1, None)
            .expect("delete")
            .entry;

        assert_eq!(texts(&entry.versions), vec!["raw"], "{name}");
        assert_eq!(entry.recording_servers, vec![kept(name, LATER)], "{name}");
        assert_eq!(get(&conn, id).recording_servers, entry.recording_servers);
    }
}

#[test]
fn transcribing_again_with_the_same_text_keeps_that_the_server_got_it() {
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");

        let entry = add_transcription_with_conn(&conn, id, again("raw", wrote(name)), LATER)
            .expect("transcribe again");

        assert_eq!(texts(&entry.versions), vec!["raw"], "{name}");
        assert_eq!(entry.recording_servers, vec![kept(name, LATER)], "{name}");
    }
}

#[test]
fn the_same_text_again_on_this_computer_keeps_the_servers_statement() {
    // The other way round: the server wrote it, this computer gives the
    // same text again.
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");
        add_transcription_with_conn(&conn, id, again("new words", wrote(name)), LATER)
            .expect("on the server");
        add_transcription_with_conn(&conn, id, again("new words", None), LATER + 5).expect("here");
        let entry = delete_version_with_conn(&conn, id, 1, None)
            .expect("delete")
            .entry;
        assert_eq!(entry.recording_servers, vec![kept(name, LATER)], "{name}");
    }
}

#[test]
fn a_stack_started_anew_keeps_that_the_server_got_the_recording() {
    // The redo for another application's profile that transcribes again,
    // here on this computer.
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");
        add_transcription_with_conn(&conn, id, again("new words", wrote(name)), LATER)
            .expect("on the server");
        let entry = HistoryManager::update_transcription_with_conn(
            &conn,
            id,
            "other words".into(),
            None,
            None,
            TranscribedWith::default(),
            false,
        )
        .expect("anew");
        assert_eq!(texts(&entry.versions), vec!["other words"], "{name}");
        assert_eq!(entry.recording_servers, vec![kept(name, LATER)], "{name}");
    }
}

#[test]
fn several_servers_are_each_kept_with_their_first_time() {
    let conn = database();
    let id = insert(&conn, "raw");
    for (round, name) in SERVERS.iter().chain(SERVERS.iter()).enumerate() {
        add_transcription_with_conn(&conn, id, again("raw", wrote(name)), LATER + round as i64)
            .expect("transcribe again");
    }
    assert_eq!(
        get(&conn, id).recording_servers,
        vec![
            kept("DanyWhere", LATER),
            kept("trooper-frankfurt", LATER + 1),
            kept("sharplight-büro", LATER + 2)
        ]
    );
}

#[test]
fn transcribing_here_says_no_server_got_anything() {
    let conn = database();
    let id = insert(&conn, "raw");
    // No server set, and a server set that this computer ran it beside
    // without sending anything.
    let unsent = StepServer::here(
        Some("trooper-frankfurt".into()),
        ServerPart::Unreachable,
        false,
    );
    add_transcription_with_conn(&conn, id, again("raw", None), LATER).expect("same");
    add_transcription_with_conn(&conn, id, again("new", Some(unsent.clone())), LATER + 1)
        .expect("new");
    add_transcription_with_conn(&conn, id, again("new", Some(unsent)), LATER + 2)
        .expect("same again");
    let entry = delete_version_with_conn(&conn, id, 1, None)
        .expect("delete")
        .entry;
    assert_eq!(entry.recording_servers, Vec::new());
    assert_eq!(column(&conn, id, RECORDING_SERVERS_COLUMN), None);
}

/// "Transcribe Again" on `server`, whose post-processing on that server
/// gives the same text back, `round` times.
fn transcribed_again(conn: &Connection, id: i64, server: &str, rounds: usize) -> Vec<usize> {
    let mut sizes = Vec::new();
    for round in 0..rounds {
        let at = LATER + round as i64 * 1_000;
        let post = PostProcessed {
            text: "raw".into(),
            details: AiStepDetails {
                server: wrote(server),
                ..Default::default()
            },
            ..Default::default()
        };
        add_transcription_with_conn(
            conn,
            id,
            NewTranscription {
                post_processed: Some(post),
                post_process_requested: true,
                ..again("raw", wrote(server))
            },
            at,
        )
        .expect("transcribe again");
        sizes.push(column(conn, id, "versions").map_or(0, |json| json.len()));
    }
    sizes
}

#[test]
fn two_hundred_times_transcribe_again_stays_readable_and_stops_growing() {
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");
        let sizes = transcribed_again(&conn, id, name, 200);

        let entry = get(&conn, id);
        assert_eq!(texts(&entry.versions), vec!["raw"], "{name}");
        assert_eq!(entry.recording_servers, vec![kept(name, LATER)], "{name}");
        // The post-processing's request, kept once with its first time.
        let kept_step = entry.versions[0].steps[0]
            .replaced
            .as_deref()
            .expect("kept");
        assert_eq!(kept_step.at, Some(LATER), "{name}");
        assert_eq!(kept_step.replaced, None, "{name}");
        // The stored stack stops growing after the first time.
        assert_eq!(
            sizes[199], sizes[0],
            "{name}: {} → {}",
            sizes[0], sizes[199]
        );
        // An older build reads the stack with serde_json's own limit.
        let json = column(&conn, id, "versions").expect("stored");
        assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());
    }
}

#[test]
fn an_entry_stored_too_deep_is_read_with_its_texts_and_stored_flat_again() {
    let conn = database();
    let id = insert(&conn, "raw");
    conn.execute(
        "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
        params![deep_column(300), id],
    )
    .expect("store deep");

    let entry = get(&conn, id);
    assert_eq!(texts(&entry.versions), vec!["raw", "Clean."]);

    // Its next change stores it as an older build reads it.
    move_version_with_conn(&conn, id, 1, 0).expect("move");
    let json = column(&conn, id, "versions").expect("stored");
    assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());
    assert_eq!(texts(&get(&conn, id).versions), vec!["Clean.", "raw"]);
}

#[test]
fn post_processing_again_on_a_server_and_deleting_it_keeps_its_request() {
    for name in SERVERS {
        let conn = database();
        let id = insert(&conn, "raw");
        let post = PostProcessed {
            text: "Clean.".into(),
            details: AiStepDetails {
                server: wrote(name),
                ..Default::default()
            },
            ..Default::default()
        };
        store_post_processing_with_conn(&conn, id, PostProcessTarget::OnTop, post, LATER)
            .expect("post-process");
        let entry = delete_version_with_conn(&conn, id, 1, None)
            .expect("delete")
            .entry;
        let kept_step: &VersionStep = entry.versions[0].steps[0]
            .replaced
            .as_deref()
            .expect("kept");
        assert_eq!(kept_step.server, wrote(name), "{name}");
        // A request, not the recording.
        assert_eq!(entry.recording_servers, Vec::new(), "{name}");
    }
}

#[test]
fn an_older_build_reads_and_changes_the_entry_without_losing_anything() {
    let conn = database();
    let id = insert(&conn, "raw");
    add_transcription_with_conn(
        &conn,
        id,
        again("new words", wrote("trooper-frankfurt")),
        LATER,
    )
    .expect("on the server");
    delete_version_with_conn(&conn, id, 1, None).expect("delete");
    let servers = column(&conn, id, RECORDING_SERVERS_COLUMN).expect("kept");

    // An older build selects only the columns it knows, reads the stack
    // and writes it back with a change of its own.
    let stack: String = conn
        .query_row(
            "SELECT versions FROM transcription_history WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .expect("read");
    let read = StackColumns {
        transcription: "raw",
        versions: Some(&stack),
        ..Default::default()
    }
    .versions();
    assert_eq!(texts(&read), vec!["raw"]);
    conn.execute(
        "UPDATE transcription_history SET versions = ?1, transcription_text = 'raw' WHERE id = ?2",
        params![stack, id],
    )
    .expect("an older build's write");
    assert_eq!(column(&conn, id, RECORDING_SERVERS_COLUMN), Some(servers));

    // Back with this build, a change keeps it.
    let entry = save_version_with_conn(&conn, id, 0, "mine", SaveVersionMode::New, LATER + 9)
        .expect("edit");
    assert_eq!(
        entry.recording_servers,
        vec![kept("trooper-frankfurt", LATER)]
    );
}

#[test]
fn a_column_a_later_build_wrote_is_left_as_it_is() {
    let conn = database();
    let id = insert(&conn, "raw");
    let later = r#"{"servers":[{"name":"trooper-frankfurt"}]}"#;
    conn.execute(
        "UPDATE transcription_history SET recording_servers = ?1 WHERE id = ?2",
        params![later, id],
    )
    .expect("a later build's column");
    add_transcription_with_conn(&conn, id, again("raw", wrote("DanyWhere")), LATER)
        .expect("transcribe again");
    assert_eq!(get(&conn, id).recording_servers, Vec::new());
    assert_eq!(
        column(&conn, id, RECORDING_SERVERS_COLUMN).as_deref(),
        Some(later)
    );
}

#[test]
fn a_statement_this_build_cannot_read_is_said_to_be_unknown_and_stays() {
    let conn = database();
    let id = insert(&conn, "raw");
    let later_build = r#"{"servers":[{"host":"trooper-frankfurt"}]}"#;
    conn.execute(
        "UPDATE transcription_history SET recording_servers = ?1 WHERE id = ?2",
        params![later_build, id],
    )
    .expect("a later build's statement");

    let before = get(&conn, id);
    assert!(before.recording_servers.is_empty());
    assert!(before.recording_servers_unreadable, "unknown, not 'none'");

    let entry = add_transcription_with_conn(&conn, id, again("again", wrote("DanyWhere")), LATER)
        .expect("transcribe again");

    assert!(entry.recording_servers_unreadable);
    assert_eq!(
        column(&conn, id, "recording_servers").as_deref(),
        Some(later_build),
        "what stands there is kept"
    );
}

#[test]
fn a_readable_or_missing_statement_is_not_unknown() {
    let conn = database();
    let id = insert(&conn, "raw");
    assert!(!get(&conn, id).recording_servers_unreadable);
    let entry = add_transcription_with_conn(&conn, id, again("raw", wrote("DanyWhere")), LATER)
        .expect("transcribe again");
    assert!(!entry.recording_servers_unreadable);
    assert_eq!(entry.recording_servers.len(), 1);
}

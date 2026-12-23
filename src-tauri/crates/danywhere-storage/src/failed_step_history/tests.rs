use super::*;
use danywhere_core::dictation_record::DictationRecord;
use danywhere_core::failed_request::Reached;
use danywhere_core::history_versions::{
    AiStepDetails, PostProcessTarget, PostProcessed, SentRequest, StepPrompt,
};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};

fn database() -> Connection {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    HistoryManager::apply_migrations(&mut conn).expect("migrate");
    conn
}

fn insert(conn: &Connection, text: &str) -> i64 {
    conn.execute(
        "INSERT INTO transcription_history (
            file_name, timestamp, saved, title, transcription_text
        ) VALUES ('handy-1795300000.opus', 1795300000, 0, 't', ?1)",
        params![text],
    )
    .expect("insert entry");
    conn.last_insert_rowid()
}

/// A step that failed with `reason` at `at`, its request carrying `text`.
fn failed(reason: FailureReason, at: i64, text: &str) -> FailedStep {
    let details = AiStepDetails {
        prompts: vec![StepPrompt {
            name: "Clean up".to_string(),
            text: "Correct the punctuation.".to_string(),
        }],
        provider: Some("openai".to_string()),
        model: Some("gpt-5.4-mini".to_string()),
        request: Some(SentRequest {
            system: Some("The frame.".to_string()),
            user: format!("<transcript>\n{text}\n</transcript>"),
            context_entry_ids: Vec::new(),
        }),
        took_ms: Some(812),
        ..AiStepDetails::default()
    };
    let failure = PostProcessFailure {
        reason,
        provider: Some(("openai".to_string(), "OpenAI".to_string())),
        model: Some("gpt-5.4-mini".to_string()),
        seconds: None,
    };
    FailedStep::new(at, &details, &failure, None, Reached::Yes)
}

fn kept(conn: &Connection, id: i64) -> Option<FailedStep> {
    HistoryManager::entry_with_conn(conn, id)
        .expect("entry")
        .dictation
        .and_then(|record| record.failed_step)
}

fn stored(conn: &Connection, id: i64) -> Option<String> {
    conn.query_row(
        &format!("SELECT {FAILED_STEP_COLUMN} FROM transcription_history WHERE id = ?1"),
        [id],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_failed_step_of_history_is_kept_and_read_back() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    assert_eq!(kept(&conn, id), None);
    let step = failed(FailureReason::Status(500), 1_795_300_100_000, "hallo welt").from_history();
    keep_failed_step(&conn, id, &step).expect("kept");
    assert_eq!(kept(&conn, id), Some(step));
}

#[test]
fn the_dictations_failed_step_is_written_with_its_entry() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    let step = failed(FailureReason::KeyRefused, 1_795_300_000_500, "hallo welt");
    crate::dictation_record_history::record_entry_made(
        &conn,
        id,
        &DictationRecord {
            failed_step: Some(step.clone()),
            ..DictationRecord::default()
        },
    )
    .expect("record");
    assert_eq!(kept(&conn, id), Some(step.clone()));
    // A record without one leaves it.
    crate::dictation_record_history::record_entry_made(&conn, id, &DictationRecord::default())
        .expect("record");
    assert_eq!(kept(&conn, id), Some(step));
}

#[test]
fn a_second_failure_replaces_the_first() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    let first = failed(FailureReason::Timeout, 1_795_300_100_000, "hallo welt");
    let second = failed(FailureReason::RateLimited, 1_795_300_200_000, "hallo welt").from_history();
    keep_failed_step(&conn, id, &first).expect("kept");
    keep_failed_step(&conn, id, &second).expect("kept");
    assert_eq!(kept(&conn, id), Some(second));
}

#[test]
fn a_later_success_keeps_the_last_failure() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    let step = failed(FailureReason::Status(503), 1_795_300_100_000, "hallo welt").from_history();
    keep_failed_step(&conn, id, &step).expect("kept");
    crate::history_stack::store_post_processing_with_conn(
        &conn,
        id,
        PostProcessTarget::OnTop,
        PostProcessed {
            text: "Hallo Welt.".to_string(),
            prompt: Some("Correct the punctuation.".to_string()),
            prompt_name: Some("Clean up".to_string()),
            spoken_instruction: false,
            details: AiStepDetails::default(),
        },
        1_795_300_200_000,
    )
    .expect("stored");
    let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
    assert_eq!(entry.versions.len(), 2);
    assert_eq!(kept(&conn, id), Some(step));
}

#[test]
fn deleting_the_entry_deletes_its_failed_step() {
    let dir = tempfile::tempdir().unwrap();
    let history = crate::history::HistoryManager::open(
        dir.path(),
        std::sync::Arc::new(Quiet),
        std::sync::Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("open");
    let conn = history.connection_for_a_test().unwrap();
    let id = insert(&conn, "geheimer Text, der gehen soll");
    let other = insert(&conn, "bleibt");
    keep_failed_step(
        &conn,
        id,
        &failed(
            FailureReason::Status(500),
            1,
            "geheimer Text, der gehen soll",
        ),
    )
    .expect("kept");
    keep_failed_step(
        &conn,
        other,
        &failed(FailureReason::Status(500), 1, "bleibt"),
    )
    .expect("kept");
    danywhere_core::runtime::block_on(history.delete_entry(id)).expect("deleted");
    let left: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM transcription_history WHERE {FAILED_STEP_COLUMN} LIKE '%geheimer%'"
            ),
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    assert!(kept(&conn, other).is_some());
}

struct Quiet;
impl danywhere_core::events::EventSink for Quiet {
    fn send(&self, _event: danywhere_core::events::CoreEvent) {}
}

/// Every column the version before this one (0.10.2) reads of an entry.
const COLUMNS_BEFORE: &str = "id, file_name, timestamp, saved, title, transcription_text, \
    post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
    language_source, recording_removed, transcription_correction, post_processed_correction, \
    post_processed_from_correction, window_app_id, window_app_name, window_title, \
    context_entry_ids, sent_as_context, word_replacements, versions, transcription_model, \
    spoken_instruction, spoken_instruction_file, selected_text, selected_text_sent, \
    dictation_profile, dictation_end, post_process_failure, delivered, context_outcome, \
    failed_requests, sent_as_context_maybe, server_needed, own_post_process_requested, \
    recording_servers";

#[test]
fn a_database_of_the_version_before_opens_and_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    // The database as the version before left it: every column but this.
    let before = {
        let mut conn = Connection::open(&path).unwrap();
        HistoryManager::apply_migrations(&mut conn).unwrap();
        conn.execute(
            &format!("ALTER TABLE transcription_history DROP COLUMN {FAILED_STEP_COLUMN}"),
            [],
        )
        .unwrap();
        let id = insert(&conn, "von vorher");
        conn.execute(
            "UPDATE transcription_history SET post_process_failure = ?1 WHERE id = ?2",
            params![r#"{"reason":"status","status":500}"#, id],
        )
        .unwrap();
        HistoryManager::entry_with_conn(&conn, id).ok();
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        (id, version)
    };
    let history = HistoryManager::open(
        dir.path(),
        std::sync::Arc::new(Quiet),
        std::sync::Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("opens");
    let conn = history.connection_for_a_test().unwrap();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, before.1, "the version before still knows it");
    let entry = HistoryManager::entry_with_conn(&conn, before.0).expect("entry");
    assert_eq!(entry.transcription_text, "von vorher");
    let record = entry.dictation.expect("its record");
    assert_eq!(
        record.post_process_failure.as_deref(),
        Some(r#"{"reason":"status","status":500}"#)
    );
    assert_eq!(record.failed_step, None);
    assert_eq!(stored(&conn, before.0), None);
}

#[test]
fn a_database_with_a_failed_step_opens_in_the_version_before() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    keep_failed_step(
        &conn,
        id,
        &failed(FailureReason::Status(500), 1, "hallo welt"),
    )
    .expect("kept");
    // What the version before reads of an entry still answers, row for
    // row, and its migrations add nothing.
    let (count, text): (i64, String) = conn
        .query_row(
            &format!(
                "SELECT COUNT(*), MAX(transcription_text) FROM (SELECT {COLUMNS_BEFORE} FROM transcription_history)"
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((count, text.as_str()), (1, "hallo welt"));
    let mut again = conn;
    HistoryManager::apply_migrations(&mut again).expect("migrates again");
    assert!(stored(&again, id).is_some());
}

#[test]
fn no_key_reaches_the_column() {
    let conn = database();
    let id = insert(&conn, "hallo welt");
    let failure = PostProcessFailure {
        reason: FailureReason::other(
            "error at https://alice:hunter2-made-up-pass@llm.example.org/v1?key=AIzaSyD-made-up-0123456789abcdefghij: Bearer sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t",
        ),
        provider: Some(("custom".to_string(), "Custom".to_string())),
        model: Some("local-llama".to_string()),
        seconds: None,
    };
    let step = FailedStep::new(
        1,
        &AiStepDetails::default(),
        &failure,
        danywhere_core::failed_step::answer_shown(
            r#"API request failed with status 500: {"error":"bad key sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t","token":"Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw"}"#,
        ),
        Reached::Yes,
    );
    keep_failed_step(&conn, id, &step).expect("kept");
    let column = stored(&conn, id).expect("stored");
    for secret in [
        "hunter2-made-up-pass",
        "AIzaSyD-made-up-0123456789abcdefghij",
        "sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t",
        "Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw",
    ] {
        assert!(!column.contains(secret), "{secret} in {column}");
    }
}

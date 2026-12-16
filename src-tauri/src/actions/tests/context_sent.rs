//! DanyWhere: the earlier dictations a post-processing's request takes as
//! context count as sent as the request goes out, whatever becomes of it:
//! a dictation cancelled while it is out, a redo or a job from History
//! that fails or is cancelled afterwards (`SentAsContext`). A request that
//! never found a connection sent none of them, nor the selection; and a
//! post-processing asked for that asked nobody keeps that nobody got a
//! request (`failed_request`).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use danywhere_core::dictation_context::{ContextBlock, SentAsContext};
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::prompt_frame::SelectionUse;
use danywhere_core::settings::AppSettings;

use super::{marker_block, post_process_settings, serve_never, serve_once_with, NOWHERE};

/// What was noted as sent as context, each time.
#[derive(Default)]
struct Noted(Mutex<Vec<Vec<i64>>>);

impl SentAsContext for Noted {
    fn sent_as_context(&self, ids: &[i64]) {
        self.0.lock().unwrap().push(ids.to_vec());
    }
}

impl Noted {
    fn ids(&self) -> Vec<Vec<i64>> {
        self.0.lock().unwrap().clone()
    }
}

/// The context block with a selection that goes along as context.
fn with_selection() -> ContextBlock {
    ContextBlock {
        selection: Some(SelectionUse::Context),
        selected_text: Some("the selected text".to_string()),
        ..marker_block()
    }
}

async fn processing(
    noted: &Noted,
    settings: &AppSettings,
    text: &str,
    block: Option<ContextBlock>,
) -> ProcessedTranscription {
    super::super::process_transcription_through(
        None,
        Some(noted),
        settings,
        text,
        None,
        true,
        &[],
        None,
        |_| block,
    )
    .await
}

fn process(
    noted: &Noted,
    settings: &AppSettings,
    text: &str,
    block: Option<ContextBlock>,
) -> ProcessedTranscription {
    danywhere_core::runtime::block_on(processing(noted, settings, text, block))
}

#[test]
fn a_request_that_found_no_connection_sent_no_context() {
    let noted = Noted::default();
    let processed = process(
        &noted,
        &post_process_settings(NOWHERE),
        "hello",
        Some(with_selection()),
    );
    assert_eq!(
        processed.post_process_failure.map(|failure| failure.reason),
        Some(FailureReason::Unreachable)
    );
    assert!(processed.context_entry_ids.is_empty());
    assert_eq!(processed.selection_sent, None);
    assert!(noted.ids().is_empty(), "{:?}", noted.ids());
}

#[test]
fn a_request_the_provider_refused_sent_its_context_as_it_went() {
    let url = serve_once_with(
        "401 Unauthorized",
        r#"{"error":{"message":"Incorrect API key provided"}}"#,
    );
    let noted = Noted::default();
    let processed = process(
        &noted,
        &post_process_settings(&url),
        "hello",
        Some(with_selection()),
    );
    assert!(processed.post_process_failure.is_some());
    assert_eq!(processed.context_entry_ids, vec![1]);
    assert_eq!(processed.selection_sent, Some(SelectionUse::Context));
    assert_eq!(noted.ids(), vec![vec![1]]);
}

#[test]
fn a_dictation_cancelled_while_its_request_is_out_sent_its_context() {
    let (url, _hold) = serve_never();
    let settings = post_process_settings(&url);
    let noted = Noted::default();
    let started = Instant::now();
    let finished =
        danywhere_core::runtime::block_on(danywhere_core::cancellation::complete_unless_cancelled(
            processing(&noted, &settings, "hello", Some(marker_block())),
            || started.elapsed() > Duration::from_secs(1),
        ));
    assert!(finished.is_none(), "cancelled");
    assert_eq!(noted.ids(), vec![vec![1]]);
}

#[test]
fn a_dictation_cancelled_before_its_request_went_sent_no_context() {
    let (url, _hold) = serve_never();
    let settings = post_process_settings(&url);
    let noted = Noted::default();
    let finished =
        danywhere_core::runtime::block_on(danywhere_core::cancellation::complete_unless_cancelled(
            processing(&noted, &settings, "hello", Some(marker_block())),
            || true,
        ));
    assert!(finished.is_none(), "cancelled");
    assert!(noted.ids().is_empty(), "{:?}", noted.ids());
}

#[test]
fn a_post_processing_asked_for_that_asked_nobody_keeps_that_nobody_got_it() {
    // No speech and no instruction: nothing to ask for. The entry's record
    // then says nothing went, rather than nothing at all.
    let noted = Noted::default();
    let processed = process(&noted, &post_process_settings(NOWHERE), "   ", None);
    assert_eq!(processed.post_processed_text, None);
    let request = processed.post_process_sent.expect("kept");
    assert!(!request.went_out(), "{request:?}");
    // Without post-processing asked for, nothing is kept.
    let processed = danywhere_core::runtime::block_on(super::super::process_transcription_through(
        None,
        Some(&noted),
        &post_process_settings(NOWHERE),
        "hello",
        None,
        false,
        &[],
        None,
        |_| None,
    ));
    assert_eq!(processed.post_process_sent, None);
}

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
use danywhere_core::failed_request::Reached;
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::prompt_frame::SelectionUse;
use danywhere_core::settings::AppSettings;

use super::{marker_block, post_process_settings, serve_never, serve_once_with, NOWHERE};

/// What was noted as sent as context, each time, and how surely.
#[derive(Default)]
struct Noted(Mutex<Vec<(Vec<i64>, Reached)>>);

impl SentAsContext for Noted {
    fn sent_as_context(&self, ids: &[i64], reached: Reached) {
        self.0.lock().unwrap().push((ids.to_vec(), reached));
    }
}

impl Noted {
    /// The entries noted as having gone out, surely or maybe (History
    /// marks nothing for `No`).
    fn ids(&self) -> Vec<Vec<i64>> {
        self.marks().into_iter().map(|(ids, _)| ids).collect()
    }

    /// [`Self::ids`] with how surely they went.
    fn marks(&self) -> Vec<(Vec<i64>, Reached)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, reached)| *reached != Reached::No)
            .cloned()
            .collect()
    }
}

/// The context block with a selection that goes along as context.
fn with_selection() -> ContextBlock {
    ContextBlock {
        selection: Some(SelectionUse::Context),
        selected_text: Some("the selected text".to_string()),
        selection_app: None,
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
        None,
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
    // The provider answered: it surely got them.
    assert_eq!(noted.marks(), vec![(vec![1], Reached::Yes)]);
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
    // No answer came: they may have reached the provider, no more.
    assert_eq!(noted.marks(), vec![(vec![1], Reached::Maybe)]);
}

#[test]
fn a_request_without_an_answer_in_time_may_have_sent_its_context() {
    let (url, _hold) = serve_never();
    let mut settings = post_process_settings(&url);
    settings.post_process_timeout_secs = danywhere_core::llm_timeouts::MIN_SECS;
    let noted = Noted::default();
    let processed = process(&noted, &settings, "hello", Some(marker_block()));
    assert_eq!(
        processed.post_process_failure.map(|failure| failure.reason),
        Some(FailureReason::Timeout)
    );
    assert_eq!(noted.marks(), vec![(vec![1], Reached::Maybe)]);
}

#[test]
fn context_given_to_the_local_model_stayed_on_this_computer() {
    use super::super::on_server::AtServer;
    // The local model answered, and the local model ran out of time: its
    // helper is on this computer, so the earlier dictations never left it.
    for running in [false, true] {
        let noted = Noted::default();
        let at_server = AtServer::default();
        at_server.provider_asked(danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID, "gemma");
        at_server.provider_log().begin();
        if !running {
            at_server.provider_log().end(Reached::Yes);
        }
        drop(super::super::ContextOnItsWay {
            noted: Some(&noted),
            ids: vec![1, 2],
            at_server: &at_server,
        });
        assert!(noted.marks().is_empty(), "running: {running}");
        assert_eq!(at_server.left(), Reached::No, "running: {running}");
        assert!(at_server.reached_anybody(), "running: {running}");
    }
}

#[test]
fn what_the_local_model_read_is_kept_with_the_entry() {
    use super::super::on_server::AtServer;
    // The local model answered: the entry keeps the earlier dictations,
    // the selection and the pieces it read, as History's step names
    // them, and no earlier entry counts as sent.
    let block = ContextBlock {
        entry_ids: vec![1, 2],
        pieces: vec![danywhere_core::collected_context::ContextPiece {
            text: "a piece".to_string(),
            app: Some("Notes".to_string()),
        }],
        ..with_selection()
    };
    let noted = Noted::default();
    let at_server = AtServer::default();
    at_server.provider_asked(danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID, "gemma");
    at_server.provider_log().begin();
    at_server.provider_log().end(Reached::Yes);
    let carried = super::super::carried_along(Some(&block), true, false, &at_server)
        .expect("kept with the entry");
    assert_eq!(carried.entry_ids, vec![1, 2]);
    assert_eq!(carried.selection, Some(SelectionUse::Context));
    assert_eq!(carried.pieces, block.pieces);
    drop(super::super::ContextOnItsWay {
        noted: Some(&noted),
        ids: block.entry_ids.clone(),
        at_server: &at_server,
    });
    assert!(noted.marks().is_empty(), "{:?}", noted.marks());
    // The local model that didn't start read nothing.
    let not_started = AtServer::default();
    not_started.provider_asked(danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID, "gemma");
    assert!(
        super::super::carried_along(Some(&block), true, false, &not_started).is_none(),
        "nothing read"
    );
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
    assert!(!request.left_this_computer(), "{request:?}");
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
        None,
    ));
    assert_eq!(processed.post_process_sent, None);
}

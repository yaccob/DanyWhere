//! DanyWhere: "Insert" while a test dictation waits for a language model
//! (`danywhere_core::insert_now`), as `FakePorts` plays the app's side.

use super::FakePorts;
use danywhere_core::insert_now::{unless_asked, InsertNow, Offers, Waiting};
use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::post_processing::ProcessedTranscription;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The app's side: its board, whether the dictation is the newest and what
/// the overlay and the tray were told.
#[derive(Clone)]
pub struct InsertSide {
    pub board: InsertNow,
    pub newest: Arc<AtomicBool>,
    pub told: Arc<Mutex<Vec<bool>>>,
    /// The redo at the dictation's end waits for a model that never answers.
    pub redo_waits: Arc<AtomicBool>,
    /// So does the check of the word lists' names.
    pub check_waits: Arc<AtomicBool>,
    over: Arc<AtomicBool>,
}

impl Default for InsertSide {
    fn default() -> Self {
        Self::offering_after(danywhere_core::insert_now::OFFER_AFTER)
    }
}

struct Told(InsertSide);

impl Offers for Told {
    fn newest(&self) -> bool {
        self.0.newest.load(Ordering::SeqCst)
    }

    fn told(&self, offered: bool) {
        self.0.told.lock().unwrap().push(offered);
    }
}

impl InsertSide {
    pub fn offering_after(after: Duration) -> Self {
        Self {
            board: InsertNow::offering_after(after),
            newest: Arc::new(AtomicBool::new(true)),
            told: Arc::default(),
            redo_waits: Arc::default(),
            check_waits: Arc::default(),
            over: Arc::default(),
        }
    }

    pub(super) fn waiting(&self) -> Arc<Waiting> {
        self.board.waiting(Told(self.clone()))
    }

    /// What the app's redo does where it asks a language model.
    pub(super) fn redo(&self) {
        if self.redo_waits.load(Ordering::SeqCst) {
            let waited = unless_asked(std::future::pending::<()>());
            let _ = danywhere_core::runtime::block_on(waited);
        }
    }

    pub(super) fn check_waits(&self) -> bool {
        self.check_waits.load(Ordering::SeqCst)
    }

    /// The test's dictation is over, for whoever watches it.
    pub fn over(&self) {
        self.over.store(true, Ordering::SeqCst);
    }

    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    /// Clicks "Insert" as soon as it is offered, `within` at most; whether
    /// it was.
    pub fn click_once_offered(&self, within: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < within {
            if self.board.ask() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }
}

impl FakePorts {
    /// DanyWhere: "Insert" as the overlay and the tray have it.
    pub fn insert(&self) -> &InsertSide {
        &self.0.insert
    }

    /// Whether the dictation was cancelled by now.
    pub fn was_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }
}

/// A post-processing that failed with `failure` before anybody was asked.
pub(super) fn failed(transcription: &str, failure: PostProcessFailure) -> ProcessedTranscription {
    ProcessedTranscription {
        final_text: transcription.to_string(),
        post_processed_text: None,
        post_process_prompt: None,
        post_process_prompt_name: None,
        post_process_details: Default::default(),
        // Nobody was asked.
        post_process_sent: Some(danywhere_core::failed_request::FailedRequest::new(0)),
        post_process_failed_step: None,
        post_process_failure: Some(failure),
        let_go: false,
        post_process_effort_refused_by: None,
        post_process_server_fallback: false,
        context_entry_ids: Vec::new(),
        context_outcome: None,
        pieces_sent: Vec::new(),
    }
}

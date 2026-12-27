//! DanyWhere: "Insert" while a test dictation waits for a language model
//! (`danywhere_core::insert_now`), as `FakePorts` plays the app's side.

use super::{Event, FakePorts};
use danywhere_core::insert_now::{unless_asked, InsertNow, Offer, Offers, Waiting};
use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::transcription_coordinator::Cancelling;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The recording sessions of an app, as its waits ask about them.
#[derive(Default)]
pub struct Sessions {
    newest: AtomicU64,
    /// The newest records or its flow works on it.
    busy: AtomicBool,
}

/// The app's side: its board, its sessions, the dictation's own and what
/// the overlay and the tray were told.
#[derive(Clone)]
pub struct InsertSide {
    pub board: InsertNow,
    session: u64,
    sessions: Arc<Sessions>,
    /// The wait of the dictation under way.
    waiting: Arc<Mutex<Option<Arc<Waiting>>>>,
    pub told: Arc<Mutex<Vec<bool>>>,
    /// The redo at the dictation's end waits for a model that never answers.
    pub redo_waits: Arc<AtomicBool>,
    /// That model does answer, after so long.
    redo_answers: Arc<Mutex<Option<Duration>>>,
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
    fn newest(&self) -> u64 {
        self.0.sessions.newest.load(Ordering::SeqCst)
    }

    fn busy(&self) -> bool {
        self.0.sessions.busy.load(Ordering::SeqCst)
    }

    fn told(&self, offer: Offer) {
        self.0.told.lock().unwrap().push(offer.stands);
    }
}

impl InsertSide {
    pub fn offering_after(after: Duration) -> Self {
        Self {
            board: InsertNow::offering_after(after),
            session: 0,
            sessions: Arc::default(),
            waiting: Arc::default(),
            told: Arc::default(),
            redo_waits: Arc::default(),
            redo_answers: Arc::default(),
            check_waits: Arc::default(),
            over: Arc::default(),
        }
    }

    pub(super) fn waiting(&self) -> Arc<Waiting> {
        let mut waiting = self.waiting.lock().unwrap();
        let new = || self.board.waiting(self.session, Told(self.clone()));
        waiting.get_or_insert_with(new).clone()
    }

    /// The flow ended: the next dictation has a wait of its own.
    pub(super) fn finished(&self) {
        self.waiting.lock().unwrap().take();
    }

    /// A newer dictation begins to record in the same app; its side.
    pub fn next_begins(&self) -> Self {
        let session = self.sessions.newest.fetch_add(1, Ordering::SeqCst) + 1;
        self.sessions.busy.store(true, Ordering::SeqCst);
        Self {
            board: self.board.clone(),
            session,
            sessions: self.sessions.clone(),
            ..Self::default()
        }
    }

    /// The newest one's flow ended, or it was cancelled.
    pub fn newest_is_through(&self) {
        self.sessions.busy.store(false, Ordering::SeqCst);
    }

    /// × or Escape, once every flow ended: whatever is on its way in.
    pub(super) fn cancel(&self) {
        let cancelling = Cancelling {
            inserting: true,
            ..Default::default()
        };
        self.board.cancel(&cancelling, self.session);
    }

    /// Clicks "Insert" where it is offered now; whether it counted.
    pub fn click(&self) -> bool {
        let offer = self.board.offer();
        offer.stands && self.board.ask(offer.turn)
    }

    /// What the app's redo does where it asks a language model.
    pub(super) fn redo(&self) {
        if self.redo_waits.load(Ordering::SeqCst) {
            let answers = *self.redo_answers.lock().unwrap();
            let waited = unless_asked(async {
                match answers {
                    Some(after) => tokio::time::sleep(after).await,
                    None => std::future::pending().await,
                }
            });
            let _ = danywhere_core::runtime::block_on(waited);
        }
    }

    pub fn redo_answers_after(&self, after: Duration) {
        *self.redo_answers.lock().unwrap() = Some(after);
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
            if self.click() {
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

    /// Whether the dictation's flow handed its text to the paste thread.
    pub fn text_on_its_way(&self) -> bool {
        self.0.events.lock().unwrap().contains(&Event::SpawnPaste)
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

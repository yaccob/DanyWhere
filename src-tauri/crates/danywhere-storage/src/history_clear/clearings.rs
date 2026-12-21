//! DanyWhere: the clearings of one run, from "Clear" to their end: each is
//! hidden at once, can be taken back with "Undo" for
//! `history_clear::UNDO_SECONDS`, and is finished then on a thread of its
//! own, when the app quits ([`Clearings::finish_all`]) or at the next start
//! ([`Clearings::at_start`]) at the latest. After a clearing the space goes
//! back to the disk (`VACUUM`) once no dictation runs.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use log::{info, warn};

use crate::history::HistoryManager;
use danywhere_core::history_clear::{ClearBatch, ClearRequest, UNDO_SECONDS};

/// How long [`Clearings`] waits for no dictation to run before it gives
/// the space back, looking every [`LOOK_EVERY`]; past it the next clearing
/// tries again.
const IDLE_WITHIN: Duration = Duration::from_secs(120);
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The clearings of one run.
pub struct Clearings {
    history: Arc<HistoryManager>,
    /// How long "Undo" can take a clearing back.
    undo_for: Duration,
    /// Whether no dictation runs now, so the database may be held.
    idle: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Told the entries a clearing hid: the History jobs at work on one of
    /// them are cancelled, as when one entry is deleted.
    on_hidden: Arc<dyn Fn(&[i64]) + Send + Sync>,
    /// The clearings "Undo" can still take back.
    waiting: Arc<Mutex<HashSet<i64>>>,
}

impl Clearings {
    pub fn new(
        history: Arc<HistoryManager>,
        idle: Arc<dyn Fn() -> bool + Send + Sync>,
        on_hidden: Arc<dyn Fn(&[i64]) + Send + Sync>,
    ) -> Self {
        Self::with_undo_for(
            history,
            Duration::from_secs(UNDO_SECONDS),
            idle,
            on_hidden,
        )
    }

    /// [`Self::new`] with another time for "Undo", for tests.
    pub fn with_undo_for(
        history: Arc<HistoryManager>,
        undo_for: Duration,
        idle: Arc<dyn Fn() -> bool + Send + Sync>,
        on_hidden: Arc<dyn Fn(&[i64]) + Send + Sync>,
    ) -> Self {
        Self {
            history,
            undo_for,
            idle,
            on_hidden,
            waiting: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// At the start: finishes what a crash, a quit or a locked file left,
    /// and gives the space back where it deleted anything.
    pub fn at_start(&self) {
        match self.history.finish_every_clearing() {
            Ok(done) if done.deleted > 0 => self.give_space_back_when_idle(),
            Ok(_) => {}
            Err(e) => warn!("History's clearings couldn't be finished at the start: {e}"),
        }
    }

    /// Hides what `request` takes and finishes it after the time for
    /// "Undo"; `None` where it takes nothing.
    pub fn clear(&self, request: &ClearRequest) -> Result<Option<ClearBatch>> {
        let Some((batch, ids)) = self.history.hide_with_ids(request)? else {
            return Ok(None);
        };
        (self.on_hidden)(&ids);
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(batch.batch);
        let history = self.history.clone();
        let waiting = self.waiting.clone();
        let idle = self.idle.clone();
        let undo_for = self.undo_for;
        let number = batch.batch;
        std::thread::Builder::new()
            .name("history-clearing".into())
            .spawn(move || {
                std::thread::sleep(undo_for);
                let due = waiting
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&number);
                if due {
                    finish(&history, number);
                    give_space_back_when_idle(&history, &*idle);
                }
            })?;
        Ok(Some(batch))
    }

    /// Takes clearing `batch` back while "Undo" can; how many entries came
    /// back (none once it was finished).
    pub fn undo(&self, batch: i64) -> Result<u32> {
        let can = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&batch);
        if !can {
            return Ok(0);
        }
        match self.history.undo_clearing(batch) {
            Ok(ids) => Ok(u32::try_from(ids.len()).unwrap_or(u32::MAX)),
            Err(e) => {
                // It stays hidden, and goes as any clearing does.
                finish(&self.history, batch);
                Err(e)
            }
        }
    }

    /// When the app quits: every clearing is finished now; one that can't
    /// be is finished at the next start.
    pub fn finish_all(&self) {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        if let Err(e) = self.history.finish_every_clearing() {
            warn!("History's clearings are finished at the next start: {e}");
        }
    }

    fn give_space_back_when_idle(&self) {
        let history = self.history.clone();
        let idle = self.idle.clone();
        let _ = std::thread::Builder::new()
            .name("history-vacuum".into())
            .spawn(move || give_space_back_when_idle(&history, &*idle));
    }
}

fn finish(history: &HistoryManager, batch: i64) {
    if let Err(e) = history.finish_clearing(batch) {
        warn!("History's clearing {batch} is finished at the next start: {e}");
    }
}

/// `VACUUM` once no dictation runs, within [`IDLE_WITHIN`].
fn give_space_back_when_idle(history: &HistoryManager, idle: &(dyn Fn() -> bool + Send + Sync)) {
    let started = std::time::Instant::now();
    while started.elapsed() < IDLE_WITHIN {
        if idle() {
            match history.give_space_back() {
                Ok(took) => info!("History gave the space of a clearing back in {took:?}"),
                Err(e) => warn!("History couldn't give the space of a clearing back: {e}"),
            }
            return;
        }
        std::thread::sleep(LOOK_EVERY);
    }
    info!("History gives the space of a clearing back after the next one, as dictations ran");
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::history_clear::ClearScope;

    fn history(dir: &std::path::Path) -> Arc<HistoryManager> {
        Arc::new(
            HistoryManager::open(
                dir,
                Arc::new(RecordingSink::default()),
                Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
            )
            .unwrap(),
        )
    }

    fn add(history: &HistoryManager, text: &str) -> i64 {
        let conn = history.get_connection().unwrap();
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text)
             VALUES ('', 1, 0, 't', ?1)",
            [text],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn count(history: &HistoryManager) -> i64 {
        history
            .get_connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| r.get(0))
            .unwrap()
    }

    fn all() -> ClearRequest {
        ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        }
    }

    fn clearings(history: &Arc<HistoryManager>, undo_for: Duration) -> (Clearings, Arc<Mutex<Vec<i64>>>) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let seen = told.clone();
        (
            Clearings::with_undo_for(
                history.clone(),
                undo_for,
                Arc::new(|| true),
                Arc::new(move |ids: &[i64]| seen.lock().unwrap().extend_from_slice(ids)),
            ),
            told,
        )
    }

    #[test]
    fn undo_within_the_time_brings_the_entries_back_and_tells_the_jobs_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        let a = add(&history, "a");
        let b = add(&history, "b");
        let (clearings, told) = clearings(&history, Duration::from_secs(30));
        let batch = clearings.clear(&all()).unwrap().unwrap();
        assert_eq!(*told.lock().unwrap(), vec![a, b]);
        assert_eq!(count(&history), 0);
        assert_eq!(clearings.undo(batch.batch).unwrap(), 2);
        assert_eq!(count(&history), 2);
        // Once only.
        assert_eq!(clearings.undo(batch.batch).unwrap(), 0);
    }

    #[test]
    fn after_the_time_it_is_gone_and_undo_brings_nothing_back() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        add(&history, "a");
        let (clearings, _) = clearings(&history, Duration::from_millis(50));
        let batch = clearings.clear(&all()).unwrap().unwrap();
        let waited = std::time::Instant::now();
        while !history.clearings_waiting().unwrap().is_empty() {
            assert!(waited.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(clearings.undo(batch.batch).unwrap(), 0);
        assert_eq!(count(&history), 0);
    }

    #[test]
    fn quitting_within_the_time_finishes_it() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(dir.path());
        add(&history, "a");
        let (clearings, _) = clearings(&history, Duration::from_secs(30));
        let batch = clearings.clear(&all()).unwrap().unwrap();
        clearings.finish_all();
        assert!(history.clearings_waiting().unwrap().is_empty());
        assert_eq!(clearings.undo(batch.batch).unwrap(), 0);
        assert_eq!(count(&history), 0);
    }
}

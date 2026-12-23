//! DanyWhere: a dictation's way into History, beside the way of its text
//! into the application in front. The text never waits for History: a
//! clearing may hold the database for seconds
//! (`danywhere_storage::history_clear::write_turn`), and a slow disk takes
//! its time for every commit.
//!
//! [`hand_over`] takes a finished dictation's entry, made in memory:
//!
//! - It goes whole into the note beside its recording first
//!   ([`DictationNote::unsaved`]). A crash or a quit before the entry is
//!   saved leaves it there, and the next start saves it
//!   (`HistoryManager::keep_recordings_without_entry`), which it does only
//!   for a recording no entry names, so never a second time.
//! - Saving it goes to `ports::History::for_history`, and so does all that
//!   is stored under its number later: one job after the other, in the
//!   order handed over, so two dictations' entries keep the order they
//!   were dictated in, however long the first one waits. The entry goes in
//!   with its window, its context, its pieces and, where its text is in by
//!   then, how that went, in one write ([`NewEntry`]): the note goes with
//!   it, so nothing of it could be added after the app's end.
//! - A cancel before that write leaves nothing of the dictation
//!   ([`Saving::cancel`]): the job saves nothing, and the recording and the
//!   note go at once. One that comes later leaves the entry in History.
//!
//! What the text's way still needs of History it asks the [`Saving`]: the
//! entry's number once it is there, whether the save failed, and what of
//! it the person is to be told, now or once it is known.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use log::{debug, error, warn};

use super::in_progress::DictationNote;
use super::ports::DictationPorts;
use crate::dictation_record::RecordedDelivery;
use crate::history_entry::{HistoryEntry, NewEntry};
use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::profile_redo::MadeWith;

/// A finished dictation as it goes into History.
pub(super) struct Finished {
    /// Its entry, whole but for its number, with its window, what the word
    /// list replaced and its context ([`HistoryEntry::window_context`]),
    /// and without its recording where that couldn't be saved.
    pub entry: HistoryEntry,
    /// The audio of its spoken instruction; empty without any.
    pub instruction_audio: Vec<f32>,
    /// What it was made with, for a redo, its number still to come; `None`:
    /// not remembered (a transcription that failed).
    pub made: Option<MadeWith>,
    /// Why its recording couldn't be saved and checked, if it couldn't.
    pub recording_lost: Option<String>,
}

/// How far a dictation's entry is on its way into History.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CameTo {
    /// Its job waits, for its turn or for the database.
    OnItsWay,
    /// It is written right now.
    BeingWritten,
    Saved(i64),
    /// Its note keeps it for the next start.
    NotSaved,
}

/// What is told once the save is over, if there is something to tell.
type Later = Box<dyn FnOnce(Notice) + Send>;

struct State {
    came_to: CameTo,
    /// The dictation was cancelled before its entry was in History.
    cancelled: bool,
    /// How its text went, once it did.
    delivered: Option<RecordedDelivery>,
    /// The entry was written with [`Self::delivered`].
    says_how_it_went: bool,
    /// What of the entry couldn't be saved, until somebody asked.
    notice: Option<Notice>,
    later: Option<Later>,
}

/// A dictation's entry on its way into History, shared by the job that
/// saves it and the text's way.
pub struct Saving {
    file_name: String,
    /// The note beside its recording, as [`hand_over`] wrote it.
    note: DictationNote,
    /// How many jobs History had been handed before the entry's.
    earlier_jobs: u64,
    state: Mutex<State>,
}

impl Saving {
    /// The entry of the recording `file_name` on its way, whose note says
    /// `note`, after `earlier_jobs` other jobs for History.
    pub(crate) fn begun(file_name: String, note: DictationNote, earlier_jobs: u64) -> Self {
        Self {
            file_name,
            note,
            earlier_jobs,
            state: Mutex::new(State {
                came_to: CameTo::OnItsWay,
                cancelled: false,
                delivered: None,
                says_how_it_went: false,
                notice: None,
                later: None,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The entry's number, once it is saved.
    pub fn id(&self) -> Option<i64> {
        match self.state().came_to {
            CameTo::Saved(id) => Some(id),
            CameTo::OnItsWay | CameTo::BeingWritten | CameTo::NotSaved => None,
        }
    }

    /// How many jobs History had been handed before the entry's
    /// (`ContextQuery::waits_for`).
    pub(crate) fn earlier_jobs(&self) -> u64 {
        self.earlier_jobs
    }

    /// The save failed: no entry names the dictation's recording.
    pub(super) fn failed(&self) -> bool {
        self.state().came_to == CameTo::NotSaved
    }

    /// The dictation is cancelled: its recording's name where no entry has
    /// it nor is being written with it, and the recording and the note are
    /// to go; `None`: its entry stays. Where that is being written this
    /// very moment and the write fails, its job deletes them ([`Self::over`]).
    pub(super) fn cancel(&self) -> Option<&str> {
        let mut state = self.state();
        if matches!(state.came_to, CameTo::Saved(_)) {
            return None;
        }
        state.cancelled = true;
        (state.came_to != CameTo::BeingWritten).then_some(self.file_name.as_str())
    }

    /// The entry is about to be written ([`NewEntry::ready`]): with how its
    /// text went, where it did by now; `false`: the dictation was cancelled
    /// while the entry waited.
    fn write_begins(&self, entry: &mut HistoryEntry) -> bool {
        let mut state = self.state();
        if state.cancelled {
            return false;
        }
        state.came_to = CameTo::BeingWritten;
        if let Some(delivered) = state.delivered.clone() {
            state.says_how_it_went = true;
            entry
                .dictation
                .get_or_insert_with(Default::default)
                .delivered = Some(delivered);
        }
        true
    }

    /// The text went as `delivered` says; whether the note is to say it
    /// too, since the entry isn't there yet.
    fn went(&self, delivered: &RecordedDelivery) -> bool {
        let mut state = self.state();
        state.delivered = Some(delivered.clone());
        !state.cancelled && !matches!(state.came_to, CameTo::Saved(_))
    }

    /// The save is over: the entry has number `id`, or none, and `notice`
    /// says what couldn't be saved, told outside the lock. Whether nothing
    /// of the dictation is to stay: it was cancelled and has no entry; then
    /// nothing is told.
    pub(crate) fn over(&self, id: Option<i64>, notice: Option<Notice>) -> bool {
        let mut state = self.state();
        state.came_to = id.map_or(CameTo::NotSaved, CameTo::Saved);
        if state.cancelled && id.is_none() {
            return true;
        }
        let told = match (state.later.take(), notice) {
            (Some(later), Some(notice)) => Some((later, notice)),
            (_, notice) => {
                state.notice = notice;
                None
            }
        };
        drop(state);
        if let Some((later, notice)) = told {
            later(notice);
        }
        false
    }

    /// What of the entry couldn't be saved, where the save is over; while
    /// it isn't, `later` is told once it is, if there is something to tell.
    pub(super) fn notice_or_later(
        &self,
        later: impl FnOnce(Notice) + Send + 'static,
    ) -> Option<Notice> {
        let mut state = self.state();
        if matches!(state.came_to, CameTo::OnItsWay | CameTo::BeingWritten) {
            state.later = Some(Box::new(later));
            return None;
        }
        state.notice.take()
    }
}

/// Hands `finished` over to History; `note` is what the note beside its
/// recording says so far. Comes back at once.
pub(super) fn hand_over<P: DictationPorts>(
    ports: &P,
    note: DictationNote,
    finished: Finished,
) -> Arc<Saving> {
    let Finished {
        entry,
        instruction_audio,
        made,
        recording_lost,
    } = finished;
    let file_name = entry.file_name.clone();
    let note = DictationNote {
        unsaved: Some(Box::new(entry.clone())),
        ..note
    };
    ports.keep_entry(&file_name, &note);
    let saving = Arc::new(Saving::begun(file_name, note, ports.jobs_for_history()));
    let job = {
        let (ports, saving) = (ports.clone(), Arc::clone(&saving));
        move || {
            save(
                &ports,
                &saving,
                &entry,
                &instruction_audio,
                made,
                recording_lost,
            )
        }
    };
    ports.for_history(Box::new(job));
    saving
}

/// The job that saves the entry of `saving`, with all History keeps beside
/// it.
fn save<P: DictationPorts>(
    ports: &P,
    saving: &Saving,
    entry: &HistoryEntry,
    instruction_audio: &[f32],
    made: Option<MadeWith>,
    recording_lost: Option<String>,
) {
    let new = NewEntry {
        entry,
        instruction_audio,
        pieces: &saving.note.pieces,
        text_pieces: saving.note.text_pieces.as_ref(),
        ready: &|entry| saving.write_begins(entry),
    };
    let (id, notice) = match ports.save_entry(new) {
        Ok(Some(saved)) => {
            // A dictation whose transcription failed has nothing to redo.
            if let Some(made) = made {
                ports.remember(MadeWith {
                    entry_id: saved.id,
                    ..made
                });
            }
            // DanyWhere: kept without its recording, and the notice says so
            // (review of 2026-12-05, finding 24).
            let notice = recording_lost.map(|reason| {
                Notice::new(NoticeCode::RecordingNotSaved, NoticeSource::Dictation)
                    .with_detail(reason)
            });
            (Some(saved.id), notice)
        }
        Ok(None) => {
            debug!("The dictation was cancelled before its entry was saved");
            (None, None)
        }
        Err(err) => {
            error!("Failed to save history entry: {err}");
            let notice = Notice::new(NoticeCode::HistoryNotSaved, NoticeSource::Dictation)
                .with_detail(err.to_string());
            (None, Some(notice))
        }
    };
    // DanyWhere: its entry took the row's place on History's page, or none
    // will; the note stays where the entry wasn't saved.
    ports.end_in_progress(&saving.file_name);
    if saving.over(id, notice) {
        // Also where the cancel deleted them: a save that failed since
        // wrote the note again.
        ports.discard_recording(&saving.file_name);
    }
}

/// Stores how and where the dictation's text went (`delivered`) with its
/// entry: in the entry's own write where that is still to come, else after
/// it; until then its note says it, for a next start.
pub(super) fn text_went<P: DictationPorts>(
    ports: &P,
    saving: &Arc<Saving>,
    delivered: RecordedDelivery,
) {
    if saving.went(&delivered) {
        let mut note = saving.note.clone();
        if let Some(entry) = note.unsaved.as_mut() {
            entry
                .dictation
                .get_or_insert_with(Default::default)
                .delivered = Some(delivered.clone());
        }
        // Where the entry was saved this very moment, the note stays beside
        // a recording an entry names, and the next start drops it.
        ports.keep_entry(&saving.file_name, &note);
    }
    let job = {
        let (ports, saving) = (ports.clone(), Arc::clone(saving));
        move || {
            let Some(id) = saving.id().filter(|_| !saving.state().says_how_it_went) else {
                return;
            };
            if let Err(err) = ports.record_entry_delivered(id, &delivered) {
                warn!("Failed to store where the dictation's text went: {err}");
            }
        }
    };
    ports.for_history(Box::new(job));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn on_its_way() -> Saving {
        Saving::begun("handy-1.opus".to_string(), DictationNote::default(), 0)
    }

    fn not_saved() -> Notice {
        Notice::new(NoticeCode::HistoryNotSaved, NoticeSource::Dictation)
    }

    fn entry() -> HistoryEntry {
        crate::history_entry::of_dictation(Default::default(), 1)
    }

    #[test]
    fn until_the_save_is_over_it_has_neither_a_number_nor_failed() {
        let saving = on_its_way();
        assert_eq!((saving.id(), saving.failed()), (None, false));
        assert!(saving.write_begins(&mut entry()));
        assert_eq!((saving.id(), saving.failed()), (None, false));
        assert!(!saving.over(Some(7), None));
        assert_eq!((saving.id(), saving.failed()), (Some(7), false));

        let saving = on_its_way();
        assert!(!saving.over(None, Some(not_saved())));
        assert_eq!((saving.id(), saving.failed()), (None, true));
    }

    /// A cancel at each moment of the save: where the entry isn't in
    /// History nothing stays, whoever deletes it, and an entry that is
    /// there does.
    #[test]
    fn a_cancel_leaves_the_entry_or_nothing() {
        const FILE: Option<&str> = Some("handy-1.opus");
        // While its job waits: it saves nothing, however it comes back.
        for notice in [None, Some(not_saved())] {
            let saving = on_its_way();
            assert_eq!(saving.cancel(), FILE);
            assert!(!saving.write_begins(&mut entry()));
            assert!(saving.over(None, notice), "the job deletes the rest");
            assert_eq!(saving.notice_or_later(|_| ()), None, "nothing is told");
        }
        // While it is written: the write decides.
        let saving = on_its_way();
        assert!(saving.write_begins(&mut entry()));
        assert_eq!(saving.cancel(), None);
        assert!(!saving.over(Some(7), None));
        let saving = on_its_way();
        assert!(saving.write_begins(&mut entry()));
        assert_eq!(saving.cancel(), None);
        assert!(saving.over(None, Some(not_saved())));
        // Afterwards.
        let saving = on_its_way();
        saving.over(Some(7), None);
        assert_eq!(saving.cancel(), None);
        let saving = on_its_way();
        saving.over(None, Some(not_saved()));
        assert_eq!(saving.cancel(), FILE);
    }

    /// How the text went is in the entry's own write where the text is in
    /// by then, and in the note as long as there is no entry.
    #[test]
    fn how_the_text_went_goes_in_with_an_entry_still_to_be_written() {
        let delivered = RecordedDelivery {
            way: crate::dictation_record::DeliveryWay::Pasted,
            paste_method: None,
            app_name: None,
            text: "hello".to_string(),
            append_text: String::new(),
            at: 1,
        };
        let of = |entry: &HistoryEntry| entry.dictation.clone().and_then(|made| made.delivered);

        let before = on_its_way();
        assert!(before.went(&delivered), "the note says it");
        let mut written = entry();
        assert!(before.write_begins(&mut written));
        assert_eq!(of(&written), Some(delivered.clone()));
        assert!(before.state().says_how_it_went);

        let after = on_its_way();
        let mut written = entry();
        assert!(after.write_begins(&mut written));
        assert!(after.went(&delivered), "the write may still fail");
        assert_eq!(of(&written), None);
        after.over(Some(7), None);
        assert!(!after.state().says_how_it_went, "its job stores it");
        assert!(!after.went(&delivered), "there is an entry");

        let cancelled = on_its_way();
        cancelled.cancel();
        assert!(!cancelled.went(&delivered), "the note is gone");
    }

    /// What couldn't be saved is told once: right away where it is known,
    /// else once it is, and never where all was saved.
    #[test]
    fn what_could_not_be_saved_is_told_once_now_or_later() {
        let (tell, told) = channel();
        let later = || {
            let tell = tell.clone();
            move |notice: Notice| tell.send(notice).unwrap()
        };
        let known = on_its_way();
        known.over(None, Some(not_saved()));
        assert_eq!(known.notice_or_later(later()), Some(not_saved()));
        assert_eq!(known.notice_or_later(later()), None);
        assert!(told.try_recv().is_err());

        let waits = on_its_way();
        assert_eq!(waits.notice_or_later(later()), None);
        assert!(told.try_recv().is_err());
        waits.over(Some(7), Some(not_saved()));
        assert_eq!(told.try_recv(), Ok(not_saved()));
        assert_eq!(waits.notice_or_later(later()), None);

        let saved = on_its_way();
        assert_eq!(saved.notice_or_later(later()), None);
        saved.over(Some(8), None);
        assert!(told.try_recv().is_err());
    }
}

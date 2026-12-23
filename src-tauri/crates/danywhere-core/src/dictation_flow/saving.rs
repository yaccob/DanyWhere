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
//! - Saving it, and all that is stored under its number afterwards, goes
//!   to `ports::History::for_history`: one job after the other, in the
//!   order handed over, so two dictations' entries keep the order they
//!   were dictated in, however long the first one waits.
//!
//! What the text's way still needs of History it asks the [`Saving`]: the
//! entry's number once it is there, whether the save failed, and what of
//! it the person is to be told, now or once it is known.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use log::{error, warn};

use super::in_progress::DictationNote;
use super::ports::DictationPorts;
use super::recording_not_saved;
use crate::dictation_record::RecordedDelivery;
use crate::history_entry::HistoryEntry;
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
    OnItsWay,
    Saved(i64),
    /// Its note keeps it for the next start.
    NotSaved,
}

/// What is told once the save is over, if there is something to tell.
type Later = Box<dyn FnOnce(Notice) + Send>;

struct State {
    came_to: CameTo,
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
    state: Mutex<State>,
}

impl Saving {
    /// The entry of the recording `file_name` on its way, whose note says
    /// `note`.
    pub(crate) fn begun(file_name: String, note: DictationNote) -> Self {
        Self {
            file_name,
            note,
            state: Mutex::new(State {
                came_to: CameTo::OnItsWay,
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
            CameTo::OnItsWay | CameTo::NotSaved => None,
        }
    }

    /// The save failed: no entry names the dictation's recording.
    pub(super) fn failed(&self) -> bool {
        self.state().came_to == CameTo::NotSaved
    }

    /// Its recording, where no entry names it: a cancel deletes it.
    pub(super) fn unnamed_recording(&self) -> Option<&str> {
        self.failed().then_some(self.file_name.as_str())
    }

    /// The save is over: the entry has number `id`, or none, and `notice`
    /// says what couldn't be saved. Told outside the lock.
    pub(crate) fn over(&self, id: Option<i64>, notice: Option<Notice>) {
        let mut state = self.state();
        state.came_to = id.map_or(CameTo::NotSaved, CameTo::Saved);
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
    }

    /// What of the entry couldn't be saved, where the save is over; while
    /// it isn't, `later` is told once it is, if there is something to tell.
    pub(super) fn notice_or_later(
        &self,
        later: impl FnOnce(Notice) + Send + 'static,
    ) -> Option<Notice> {
        let mut state = self.state();
        if state.came_to == CameTo::OnItsWay {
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
    let saving = Arc::new(Saving::begun(file_name, note));
    let job = {
        let (ports, saving) = (ports.clone(), Arc::clone(&saving));
        move || {
            save(
                &ports,
                &saving,
                entry,
                &instruction_audio,
                made,
                recording_lost,
            )
        }
    };
    ports.for_history(Box::new(job));
    saving
}

/// The job that saves the entry of `saving`, with what is stored under its
/// number.
fn save<P: DictationPorts>(
    ports: &P,
    saving: &Saving,
    entry: HistoryEntry,
    instruction_audio: &[f32],
    made: Option<MadeWith>,
    recording_lost: Option<String>,
) {
    let context = entry.window_context.clone();
    let (id, notice) = match ports.save_entry(entry, instruction_audio) {
        Ok(saved) => {
            let id = saved.id;
            // A dictation whose transcription failed has nothing to redo
            // and was never looked at for context.
            if let Some(made) = made {
                ports.remember(MadeWith {
                    entry_id: id,
                    ..made
                });
                if let Err(err) = ports.record_entry_context(
                    id,
                    context.app().as_ref(),
                    &context.word_replacements,
                    context
                        .context_requested
                        .then_some(context.context_entry_ids.as_slice()),
                ) {
                    warn!("Failed to store the dictation's window: {err}");
                }
                // DanyWhere: and what became of its context, whether or not
                // it asked for any: how many earlier dictations went along
                // and from where, or why none did.
                if let Err(err) = ports.record_context_outcome(id, context.context_outcome.as_ref())
                {
                    warn!("Failed to store what became of the dictation's context: {err}");
                }
                // DanyWhere: and the collected context that went along.
                if let Err(err) = ports.record_entry_pieces(id, &saving.note.pieces) {
                    warn!("Failed to store the dictation's collected context: {err}");
                }
                // DanyWhere: and its text pieces, beside the transcript.
                if let Some(kept) = &saving.note.text_pieces {
                    if let Err(err) = ports.record_entry_text_pieces(id, kept) {
                        warn!("Failed to store the dictation's text pieces: {err}");
                    }
                }
            }
            let notice = recording_lost.map(|reason| recording_not_saved(ports, id, &reason));
            (Some(id), notice)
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
    saving.over(id, notice);
}

/// Stores how and where the dictation's text went (`delivered`) with its
/// entry, after it is saved; until then its note says it, for a next start.
pub(super) fn text_went<P: DictationPorts>(
    ports: &P,
    saving: &Arc<Saving>,
    delivered: RecordedDelivery,
) {
    if saving.id().is_none() {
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
            let Some(id) = saving.id() else {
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
        Saving::begun("handy-1.opus".to_string(), DictationNote::default())
    }

    fn not_saved() -> Notice {
        Notice::new(NoticeCode::HistoryNotSaved, NoticeSource::Dictation)
    }

    #[test]
    fn until_the_save_is_over_it_has_neither_a_number_nor_failed() {
        let saving = on_its_way();
        assert_eq!((saving.id(), saving.failed()), (None, false));
        assert_eq!(saving.unnamed_recording(), None, "a cancel leaves it");
        saving.over(Some(7), None);
        assert_eq!((saving.id(), saving.failed()), (Some(7), false));
        assert_eq!(saving.unnamed_recording(), None);

        let saving = on_its_way();
        saving.over(None, Some(not_saved()));
        assert_eq!((saving.id(), saving.failed()), (None, true));
        assert_eq!(saving.unnamed_recording(), Some("handy-1.opus"));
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

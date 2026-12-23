//! DanyWhere: the redo at a dictation's end while its entry is still on its
//! way into History (`dictation_flow::saving`): it works on the entry as it
//! was made, reads nothing of it from the database, and what it stores
//! waits until the entry is saved, so the text it goes in with never does.

use std::sync::{Arc, Mutex, PoisonError};

use log::warn;

use super::{for_insert, ForInsert, MadeWith, RedoPorts, Working};
use crate::collected_context::ContextPiece;
use crate::dictation_context::{ContextQuery, EntryContextOutcome, WordReplacement};
use crate::dictation_flow::saving::Saving;
use crate::history_entry::{EntryTextPieces, HistoryEntry, TranscribedWith};
use crate::history_versions::{PostProcessTarget, PostProcessed, StepServer};
use crate::notice_board::NoticeBoard;
use crate::post_process_place::ServerOffer;
use crate::post_processing::ProcessedTranscription;
use crate::server_sign::RedoSign;
use crate::settings::AppSettings;
use crate::surface::Surface;
use crate::transcript_text::WordListMatch;
use crate::transcription_result::Transcription;
use crate::word_list_check::{Asker, CheckAnswer, CheckNames};

/// A dictation whose entry was handed over to History, as a redo needs it.
pub struct OnItsWay {
    pub(crate) entry: HistoryEntry,
    /// What it was made with; its number is the entry's once it has one.
    pub(crate) made: MadeWith,
    /// The collected context's pieces that went along with it.
    pub(crate) pieces: Vec<ContextPiece>,
    /// The text pieces it put in with what was spoken.
    pub(crate) text_pieces: EntryTextPieces,
    pub(crate) saving: Arc<Saving>,
}

impl OnItsWay {
    /// Its entry, with its number where it has one already, else 0.
    pub fn entry(&self) -> HistoryEntry {
        HistoryEntry {
            id: self.saving.id().unwrap_or_default(),
            ..self.entry.clone()
        }
    }
}

/// Something a redo stores with the entry of the number it is given.
type Write = Box<dyn FnOnce(&dyn RedoPorts, i64) -> anyhow::Result<()> + Send>;

/// What a redo stores once the entry is saved ([`for_insert_on_its_way`]):
/// for `ports::History::for_history`, whose jobs run after the entry's.
#[must_use = "what the redo made is stored by `store`"]
pub struct ToStore {
    saving: Arc<Saving>,
    writes: Vec<Write>,
}

impl ToStore {
    /// Stores it through `ports`, in the redo's order; nothing where the
    /// entry couldn't be saved.
    pub fn store(self, ports: &dyn RedoPorts) {
        let Some(id) = self.saving.id() else {
            warn!("The dictation has no entry; what its redo made isn't stored");
            return;
        };
        for write in self.writes {
            if let Err(e) = write(ports, id) {
                warn!("Failed to store what the redo of entry {id} made: {e}");
            }
        }
    }
}

/// [`for_insert`] for `dictation`, whose entry may not be saved yet, and
/// what of it is to be stored once it is; `None`: nothing.
pub fn for_insert_on_its_way(
    ports: &dyn RedoPorts,
    dictation: &OnItsWay,
    look: &AppSettings,
    show: &dyn Fn(Working),
) -> (Option<ForInsert>, Option<ToStore>) {
    let redo = Unsaved {
        ports,
        dictation,
        text_pieces: Mutex::new(dictation.text_pieces.clone()),
        writes: Mutex::new(Vec::new()),
    };
    let insert = for_insert(&redo, &dictation.entry(), look, show);
    let writes = redo
        .writes
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    let to_store = (!writes.is_empty()).then(|| ToStore {
        saving: Arc::clone(&dictation.saving),
        writes,
    });
    (insert, to_store)
}

/// The ports of a redo of `dictation`: `ports`, but for what History has of
/// its entry.
struct Unsaved<'a> {
    ports: &'a dyn RedoPorts,
    dictation: &'a OnItsWay,
    /// Its text pieces, where they stand in its newest transcript.
    text_pieces: Mutex<EntryTextPieces>,
    writes: Mutex<Vec<Write>>,
}

impl Unsaved<'_> {
    fn later(
        &self,
        write: impl FnOnce(&dyn RedoPorts, i64) -> anyhow::Result<()> + Send + 'static,
    ) -> anyhow::Result<()> {
        self.writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Box::new(write));
        Ok(())
    }
}

impl CheckNames for Unsaved<'_> {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        self.ports.check_names(settings, asker, text, candidates)
    }

    fn server_offer(&self) -> Option<ServerOffer> {
        self.ports.server_offer()
    }
}

impl RedoPorts for Unsaved<'_> {
    fn stored_settings(&self) -> AppSettings {
        self.ports.stored_settings()
    }

    fn frontmost(&self) -> &dyn crate::app_profiles::FrontmostApp {
        self.ports.frontmost()
    }

    fn dictation_look(&self, stored: &AppSettings) -> AppSettings {
        self.ports.dictation_look(stored)
    }

    fn surface(&self) -> &dyn Surface {
        self.ports.surface()
    }

    fn notices(&self) -> &dyn NoticeBoard {
        self.ports.notices()
    }

    fn made_with(&self, _entry_id: i64) -> Option<MadeWith> {
        Some(self.dictation.made.clone())
    }

    fn remember(&self, made: MadeWith) {
        let _ = self.later(move |ports, entry_id| {
            ports.remember(MadeWith { entry_id, ..made });
            Ok(())
        });
    }

    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        query: &ContextQuery,
        instruction: Option<&str>,
        sign: RedoSign,
    ) -> ProcessedTranscription {
        // Earlier dictations don't wait for this one's own entry, which is
        // never among them.
        let query = ContextQuery {
            waits_for: Some(self.dictation.saving.earlier_jobs()),
            ..query.clone()
        };
        self.ports.post_process(
            settings,
            transcription,
            post_process,
            &query,
            instruction,
            sign,
        )
    }

    fn recording_session(&self) -> u64 {
        self.ports.recording_session()
    }

    fn name_check_decided(&self, sign: RedoSign, asks: bool, written: Option<&StepServer>) {
        self.ports.name_check_decided(sign, asks, written);
    }

    fn store_post_processing(
        &self,
        _entry_id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> anyhow::Result<()> {
        self.later(move |ports, id| ports.store_post_processing(id, target, result))
    }

    fn record_entry_context(
        &self,
        _entry_id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()> {
        let words = word_replacements.to_vec();
        let ids = context_entry_ids.map(<[i64]>::to_vec);
        self.later(move |ports, id| ports.record_entry_context(id, &words, ids.as_deref()))
    }

    fn record_context_outcome(
        &self,
        _entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()> {
        let outcome = outcome.cloned();
        self.later(move |ports, id| ports.record_context_outcome(id, outcome.as_ref()))
    }

    fn mark_selection_sent(&self, _entry_id: i64) -> anyhow::Result<()> {
        self.later(|ports, id| ports.mark_selection_sent(id))
    }

    fn add_failed_request(
        &self,
        _entry_id: i64,
        request: &crate::failed_request::FailedRequest,
    ) -> anyhow::Result<()> {
        let request = request.clone();
        self.later(move |ports, id| ports.add_failed_request(id, &request))
    }

    fn keep_failed_step(
        &self,
        _entry_id: i64,
        step: &crate::failed_step::FailedStep,
    ) -> anyhow::Result<()> {
        let step = step.clone();
        self.later(move |ports, id| ports.keep_failed_step(id, &step))
    }

    fn entry_pieces(&self, _entry_id: i64) -> Vec<ContextPiece> {
        self.dictation.pieces.clone()
    }

    fn entry_text_pieces(&self, _entry_id: i64) -> EntryTextPieces {
        self.text_pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record_entry_text_pieces(
        &self,
        _entry_id: i64,
        pieces: &EntryTextPieces,
    ) -> anyhow::Result<()> {
        *self
            .text_pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = pieces.clone();
        let pieces = pieces.clone();
        self.later(move |ports, id| ports.record_entry_text_pieces(id, &pieces))
    }

    fn recording_samples(&self, entry: &HistoryEntry) -> anyhow::Result<Vec<f32>> {
        self.ports.recording_samples(entry)
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        self.ports.transcribe(samples, settings)
    }

    fn update_transcription(
        &self,
        _entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
        text_pieces: usize,
    ) -> anyhow::Result<()> {
        self.later(move |ports, id| {
            ports.update_transcription(
                id,
                transcription,
                post_processed,
                prompt,
                made_with,
                post_process_requested,
                text_pieces,
            )
        })
    }
}

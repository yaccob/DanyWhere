//! A [`RedoPorts`] for tests (strand W6): fixed settings and application
//! in front, recording surface and notices, and every other request kept
//! in order.

use std::sync::{Mutex, PoisonError};

use super::{MadeWith, RedoPorts};
use crate::app_profiles::{testing::FixedFrontmost, FrontmostApp};
use crate::dictation_context::{ContextQuery, EntryContextOutcome, WordReplacement};
use crate::history_entry::{HistoryEntry, TranscribedWith};
use crate::history_versions::{PostProcessTarget, PostProcessed};
use crate::notice_board::{testing::RecordingNotices, NoticeBoard};
use crate::post_process_failure::PostProcessFailure;
use crate::post_processing::ProcessedTranscription;
use crate::settings::AppSettings;
use crate::surface::{testing::RecordingSurface, Surface};
use crate::transcription_result::Transcription;

/// A request a [`FakeRedo`] got, besides the settings, the surface and
/// the notices.
#[derive(Debug, Clone, PartialEq)]
pub enum RedoCall {
    /// `with_context`: the query had the entry's window.
    PostProcess {
        transcription: String,
        post_process: bool,
        with_context: bool,
        instruction: Option<String>,
    },
    Store {
        entry_id: i64,
        target: PostProcessTarget,
        text: String,
    },
    RecordContext {
        entry_id: i64,
        context_entry_ids: Option<Vec<i64>>,
    },
    MarkSelectionSent(i64),
    /// With the settings' model.
    Transcribe(String),
    UpdateTranscription {
        entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        post_process_requested: bool,
        text_pieces: usize,
    },
    Remember {
        entry_id: i64,
        profile_id: String,
    },
}

/// The ports of a redo, without the app.
pub struct FakeRedo {
    pub settings: AppSettings,
    pub front: FixedFrontmost,
    pub surface: RecordingSurface,
    pub notices: RecordingNotices,
    /// The last dictation, as [`RedoPorts::made_with`] answers.
    pub made: Mutex<Option<MadeWith>>,
    /// What a post-processing that runs gives: its text, or why it failed.
    pub post_processed: Result<String, PostProcessFailure>,
    /// What transcribing again hears.
    pub heard: String,
    /// DanyWhere: the language transcribing again names.
    pub heard_language: Option<String>,
    /// DanyWhere: what transcribing again says a DanyWhere server had to
    /// do with it.
    pub heard_by: Option<crate::history_versions::StepServer>,
    /// DanyWhere: transcribing again fails, after what [`Self::heard_by`]
    /// says reached a server.
    pub transcription_fails: bool,
    /// DanyWhere: what a post-processing that runs says became of the
    /// context from earlier dictations.
    pub context_outcome: Option<EntryContextOutcome>,
    /// DanyWhere: the collected context's pieces every entry keeps
    /// ([`RedoPorts::entry_pieces`]).
    pub entry_pieces: Vec<crate::collected_context::ContextPiece>,
    /// DanyWhere: the text pieces every entry's dictation put in with what
    /// was spoken ([`RedoPorts::entry_text_pieces`]).
    pub entry_text_pieces: crate::history_entry::EntryTextPieces,
    /// DanyWhere: the entry's recording (16 samples of silence as it
    /// comes), and what transcribing again hears in a run of it in place of
    /// [`Self::heard`].
    pub recording: Vec<f32>,
    pub ear: Option<fn(&[f32]) -> String>,
    /// DanyWhere: the text pieces stored again with an entry's new
    /// transcript, in order.
    kept_text_pieces: Mutex<Vec<crate::history_entry::EntryTextPieces>>,
    /// DanyWhere: whether the model that transcribes again takes the word
    /// lists as vocabulary.
    pub heard_takes_vocabulary: bool,
    /// DanyWhere: the provider the word list check asks, through
    /// `word_list_check::check`; out of the box it has no answer.
    pub provider: crate::word_list_check::testing::FakeProvider,
    /// DanyWhere: the server in use, which the word list check asks where
    /// `word_list_check::whom` says so; as it comes no session is open.
    pub server: crate::post_process_place::testing::FakeServer,
    /// DanyWhere: the word replacements each record of an entry's context
    /// stored, in order.
    replacements: Mutex<Vec<Vec<WordReplacement>>>,
    calls: Mutex<Vec<RedoCall>>,
    /// DanyWhere: the pieces of each post-processing's query, the selection
    /// an entry from a build before kept last (what its block carries,
    /// `collected_context::context_found_with_pieces`).
    pieces: Mutex<Vec<Vec<crate::collected_context::ContextPiece>>>,
    /// DanyWhere: the parts of the text of each post-processing's query.
    text_parts: Mutex<Vec<Vec<crate::context_collection::TextPart>>>,
    /// DanyWhere: the jobs for History each post-processing's query waits
    /// for.
    waits_for: Mutex<Vec<Option<u64>>>,
    /// DanyWhere: the dictation language of each post-processing's query.
    languages: Mutex<Vec<Option<String>>>,
    /// DanyWhere: what each transcription stored says of a server.
    servers: Mutex<Vec<Option<crate::history_versions::StepServer>>>,
    /// DanyWhere: what became of the context, as stored with each entry.
    outcomes: Mutex<Vec<(i64, Option<EntryContextOutcome>)>>,
    /// DanyWhere: the failed requests kept, each with its entry.
    failed_requests: Mutex<Vec<(i64, crate::failed_request::FailedRequest)>>,
    /// DanyWhere: while transcribing again, the person switches the stored
    /// settings to these (another profile in use), and the tray looks at
    /// the overlay's sign.
    pub switch_while_transcribing: Option<AppSettings>,
    switched: Mutex<Option<AppSettings>>,
    failed_steps: Mutex<Vec<(i64, crate::failed_step::FailedStep)>>,
    /// DanyWhere: the server was to post-process and didn't, and the
    /// profile's provider takes it over from this computer: each
    /// post-processing tells the overlay's ➤ of the redo's run
    /// (`RedoPorts::post_process`'s `sign`), as the app does.
    pub server_falls_back: bool,
    /// DanyWhere: the run each post-processing was to tell the way back
    /// to, in order.
    way_backs: Mutex<Vec<crate::server_sign::RedoSign>>,
    /// DanyWhere: what happens while the recording is transcribed again
    /// (the link breaks, say), once.
    pub during_transcribe: Hook,
    /// DanyWhere: what happens right before a post-processing runs (the
    /// link breaks, a dictation ends), once.
    pub before_post_process: Hook,
    /// DanyWhere: the overlay's signs a test watches: each post-processing
    /// that runs notes the signs told last at its moment
    /// ([`FakeRedo::signs_at_requests`]).
    watched: Mutex<Option<std::sync::Arc<crate::server_sign::told::testing::SignBoard>>>,
    signs_at_requests: Mutex<Vec<Option<crate::server_sign::Signs>>>,
}

/// Something a test has happen once at a moment of a redo, with its ports.
pub type Hook = Mutex<Option<Box<dyn FnOnce(&FakeRedo) + Send>>>;

/// Runs `hook` once, if it is set.
fn run_hook(hook: &Hook, ports: &FakeRedo) {
    let hook = hook.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(hook) = hook {
        hook(ports);
    }
}

impl FakeRedo {
    /// The text pieces stored again with an entry's new transcript, in
    /// order (`RedoPorts::record_entry_text_pieces`).
    pub fn kept_text_pieces(&self) -> Vec<crate::history_entry::EntryTextPieces> {
        self.kept_text_pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The overlay's signs are told to `board` from now on, and each
    /// post-processing that runs notes those told last at its moment.
    pub fn watch(&self, board: std::sync::Arc<crate::server_sign::told::testing::SignBoard>) {
        self.surface.tell_signs_to(board.clone());
        *self.watched.lock().unwrap_or_else(PoisonError::into_inner) = Some(board);
    }

    /// The signs told last when each post-processing that runs went out,
    /// in order ([`FakeRedo::watch`]).
    pub fn signs_at_requests(&self) -> Vec<Option<crate::server_sign::Signs>> {
        self.signs_at_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The run each post-processing was to tell the way back to
    /// (`RedoPorts::post_process`), in order.
    pub fn way_backs(&self) -> Vec<crate::server_sign::RedoSign> {
        self.way_backs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// `settings` stored, `front` in front and `made` the last
    /// dictation; a post-processing gives "POLISHED", transcribing
    /// again hears "hallo".
    pub fn new(settings: AppSettings, front: Option<&str>, made: Option<MadeWith>) -> Self {
        Self {
            settings,
            front: FixedFrontmost::new(front),
            surface: RecordingSurface::default(),
            notices: RecordingNotices::default(),
            made: Mutex::new(made),
            post_processed: Ok("POLISHED".to_string()),
            heard: "hallo".to_string(),
            heard_language: None,
            heard_by: None,
            transcription_fails: false,
            context_outcome: None,
            entry_pieces: Vec::new(),
            entry_text_pieces: Default::default(),
            recording: vec![0.0; 16],
            ear: None,
            kept_text_pieces: Mutex::new(Vec::new()),
            heard_takes_vocabulary: false,
            provider: crate::word_list_check::testing::FakeProvider::answering(Vec::new()),
            server: crate::post_process_place::testing::FakeServer::default(),
            replacements: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            pieces: Mutex::new(Vec::new()),
            text_parts: Mutex::new(Vec::new()),
            languages: Mutex::new(Vec::new()),
            waits_for: Mutex::new(Vec::new()),
            servers: Mutex::new(Vec::new()),
            server_falls_back: false,
            way_backs: Mutex::new(Vec::new()),
            during_transcribe: Mutex::new(None),
            before_post_process: Mutex::new(None),
            watched: Mutex::new(None),
            signs_at_requests: Mutex::new(Vec::new()),
            switch_while_transcribing: None,
            switched: Mutex::new(None),
            outcomes: Mutex::new(Vec::new()),
            failed_requests: Mutex::new(Vec::new()),
            failed_steps: Mutex::new(Vec::new()),
        }
    }

    /// DanyWhere: the failed steps kept, each with its entry's id, in order.
    pub fn failed_steps_kept(&self) -> Vec<(i64, crate::failed_step::FailedStep)> {
        self.failed_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: the failed requests kept, each with its entry, in order.
    pub fn failed_requests_kept(&self) -> Vec<(i64, crate::failed_request::FailedRequest)> {
        self.failed_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: what became of the context as it was stored, each with
    /// its entry, in order; kept apart from the requests, which tests
    /// compare as a whole.
    pub fn outcomes_kept(&self) -> Vec<(i64, Option<EntryContextOutcome>)> {
        self.outcomes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: what each transcription stored says of a DanyWhere
    /// server, in order.
    pub fn servers_kept(&self) -> Vec<Option<crate::history_versions::StepServer>> {
        self.servers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: the dictation language each post-processing went with,
    /// in order.
    pub fn languages_sent(&self) -> Vec<Option<String>> {
        self.languages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: the collected context's pieces each post-processing's
    /// query carried, in order.
    pub fn pieces_sent(&self) -> Vec<Vec<crate::collected_context::ContextPiece>> {
        self.pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: `ContextQuery::waits_for` of each post-processing's
    /// query, in order.
    pub fn waits_for(&self) -> Vec<Option<u64>> {
        self.waits_for
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: the word replacements each record of an entry's context
    /// stored, in order.
    pub fn replacements_kept(&self) -> Vec<Vec<WordReplacement>> {
        self.replacements
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The requests since the last call.
    pub fn take(&self) -> Vec<RedoCall> {
        std::mem::take(&mut *self.calls.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn push(&self, call: RedoCall) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

impl crate::word_list_check::CheckNames for FakeRedo {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a crate::word_list_check::Asker,
        text: &'a str,
        candidates: &'a [crate::transcript_text::WordListMatch],
    ) -> crate::word_list_check::CheckAnswer<'a> {
        Box::pin(crate::word_list_check::check_by(
            &self.provider,
            Some(&self.server),
            settings,
            asker,
            text,
            candidates,
        ))
    }

    fn server_offer(&self) -> Option<crate::post_process_place::ServerOffer> {
        use crate::post_process_place::ServerPostProcess;
        self.server.offer()
    }
}

impl RedoPorts for FakeRedo {
    fn stored_settings(&self) -> AppSettings {
        self.switched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| self.settings.clone())
    }

    fn frontmost(&self) -> &dyn FrontmostApp {
        &self.front
    }

    fn dictation_look(&self, stored: &AppSettings) -> AppSettings {
        stored.clone()
    }

    fn surface(&self) -> &dyn Surface {
        &self.surface
    }

    fn notices(&self) -> &dyn NoticeBoard {
        &self.notices
    }

    fn made_with(&self, entry_id: i64) -> Option<MadeWith> {
        self.made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|made| made.entry_id == entry_id)
    }

    fn recording_session(&self) -> u64 {
        self.surface.state().sessions().current()
    }

    fn name_check_decided(
        &self,
        sign: crate::server_sign::RedoSign,
        asks: bool,
        written: Option<&crate::history_versions::StepServer>,
    ) {
        self.surface.sign_name_check(sign, asks, written);
    }

    fn remember(&self, made: MadeWith) {
        self.push(RedoCall::Remember {
            entry_id: made.entry_id,
            profile_id: made.profile_id.clone(),
        });
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) = Some(made);
    }

    fn post_process(
        &self,
        _settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        query: &ContextQuery,
        instruction: Option<&str>,
        sign: crate::server_sign::RedoSign,
    ) -> ProcessedTranscription {
        self.way_backs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sign);
        self.waits_for
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.waits_for);
        run_hook(&self.before_post_process, self);
        let watched = self
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(board) = watched.filter(|_| post_process) {
            self.signs_at_requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(board.signs().last().cloned());
        }
        if self.server_falls_back && post_process {
            self.surface.sign_fell_back(sign);
        }
        self.push(RedoCall::PostProcess {
            transcription: transcription.to_string(),
            post_process,
            with_context: query.window.is_some(),
            instruction: instruction.map(str::to_string),
        });
        self.languages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.dictation_language.clone());
        let carried: Vec<crate::collected_context::ContextPiece> = query
            .pieces
            .iter()
            .chain(&query.kept_selection)
            .cloned()
            .collect();
        self.pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(carried.clone());
        self.text_parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.text_parts.clone());
        // As the app's: asked for its text while the answer was waited for.
        let let_go = post_process && crate::insert_now::asked();
        let (text, failure) = match (&self.post_processed, post_process) {
            (_, false) => (None, None),
            _ if let_go => (None, None),
            (Ok(text), true) => (Some(text.clone()), None),
            (Err(failure), true) => (None, Some(failure.clone())),
        };
        let gave_text = text.is_some();
        ProcessedTranscription {
            final_text: text.clone().unwrap_or_else(|| transcription.to_string()),
            post_processed_text: text,
            post_process_prompt: None,
            post_process_prompt_name: None,
            post_process_details: Default::default(),
            // DanyWhere: a failure's request reached the profile's
            // provider, as a refused key's does.
            post_process_sent: (failure.is_some() || let_go).then(sent_to_provider),
            post_process_failed_step: failure.as_ref().map(|failure| {
                crate::failed_step::FailedStep::new(
                    1_795_300_000_000,
                    &crate::history_versions::AiStepDetails {
                        provider: Some("openai".to_string()),
                        took_ms: Some(412),
                        ..Default::default()
                    },
                    failure,
                    None,
                    crate::failed_request::Reached::Yes,
                )
            }),
            post_process_failure: failure,
            let_go,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            // Context is looked for only when it post-processes.
            context_outcome: self.context_outcome.clone().filter(|_| post_process),
            // What its block carried went along where it gave a text.
            pieces_sent: if gave_text { carried } else { Vec::new() },
        }
    }

    fn store_post_processing(
        &self,
        entry_id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> anyhow::Result<()> {
        self.push(RedoCall::Store {
            entry_id,
            target,
            text: result.text,
        });
        Ok(())
    }

    fn record_entry_context(
        &self,
        entry_id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()> {
        self.replacements
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(word_replacements.to_vec());
        self.push(RedoCall::RecordContext {
            entry_id,
            context_entry_ids: context_entry_ids.map(<[i64]>::to_vec),
        });
        Ok(())
    }

    fn record_context_outcome(
        &self,
        entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()> {
        self.outcomes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((entry_id, outcome.cloned()));
        Ok(())
    }

    fn mark_selection_sent(&self, entry_id: i64) -> anyhow::Result<()> {
        self.push(RedoCall::MarkSelectionSent(entry_id));
        Ok(())
    }

    fn keep_failed_step(
        &self,
        entry_id: i64,
        step: &crate::failed_step::FailedStep,
    ) -> anyhow::Result<()> {
        self.failed_steps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((entry_id, step.clone()));
        Ok(())
    }

    fn add_failed_request(
        &self,
        entry_id: i64,
        request: &crate::failed_request::FailedRequest,
    ) -> anyhow::Result<()> {
        self.failed_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((entry_id, request.clone()));
        Ok(())
    }

    fn entry_pieces(&self, _entry_id: i64) -> Vec<crate::collected_context::ContextPiece> {
        self.entry_pieces.clone()
    }

    fn entry_text_pieces(&self, _entry_id: i64) -> crate::history_entry::EntryTextPieces {
        self.entry_text_pieces.clone()
    }

    fn record_entry_text_pieces(
        &self,
        _entry_id: i64,
        pieces: &crate::history_entry::EntryTextPieces,
    ) -> anyhow::Result<()> {
        self.kept_text_pieces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(pieces.clone());
        Ok(())
    }

    fn recording_samples(&self, _entry: &HistoryEntry) -> anyhow::Result<Vec<f32>> {
        Ok(self.recording.clone())
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        self.push(RedoCall::Transcribe(settings.selected_model.clone()));
        if let Some(switched) = &self.switch_while_transcribing {
            *self.switched.lock().unwrap_or_else(PoisonError::into_inner) = Some(switched.clone());
            self.surface.look_at_sign();
        }
        run_hook(&self.during_transcribe, self);
        if self.transcription_fails {
            return Err(crate::sent_recording::RecordingSent::wrap(
                anyhow::anyhow!("the server ran nothing"),
                self.heard_by.clone(),
            ));
        }
        Ok(Transcription {
            text: self
                .ear
                .map_or_else(|| self.heard.clone(), |ear| ear(&samples)),
            language: self.heard_language.clone().map(|language| {
                crate::language_decision::LanguageDecision {
                    language: Some(language),
                    source: crate::language_decision::LanguageSource::Detected,
                }
            }),
            word_replacements: Vec::new(),
            model_id: Some(settings.selected_model.clone()),
            takes_vocabulary: self.heard_takes_vocabulary,
            server: self.heard_by.clone(),
        })
    }

    fn update_transcription(
        &self,
        entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        _prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
        text_pieces: usize,
    ) -> anyhow::Result<()> {
        self.servers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(made_with.server);
        self.push(RedoCall::UpdateTranscription {
            entry_id,
            transcription,
            post_processed,
            post_process_requested,
            text_pieces,
        });
        Ok(())
    }
}

/// DanyWhere: the request of a failed post-processing of [`FakeRedo`]: it
/// reached the profile's provider.
pub fn sent_to_provider() -> crate::failed_request::FailedRequest {
    crate::failed_request::FailedRequest {
        provider: Some(crate::failed_request::ProviderReached {
            id: "anthropic".to_string(),
            model: Some("claude-fable-5-2".to_string()),
            reached: crate::failed_request::Reached::Yes,
            through_server: false,
        }),
        ..crate::failed_request::FailedRequest::new(1_795_300_000)
    }
}

impl FakeRedo {
    /// DanyWhere: the parts of the text each post-processing's query
    /// carried, in turn.
    pub fn text_parts(&self) -> Vec<Vec<crate::context_collection::TextPart>> {
        self.text_parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

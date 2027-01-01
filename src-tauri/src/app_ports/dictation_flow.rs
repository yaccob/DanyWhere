//! DanyWhere: the app's side of the ports of a dictation's end
//! (`dictation_flow::ports`), over the `AppHandle` and its managers. Each
//! method is what the end of a dictation called inline before it went
//! through ports. Moved here from `dictation_flow` in step 1g of the backend
//! rework, with what else the flow needs of the app: post-processing with
//! History as context, saving a recording, and the cut for a spoken
//! instruction (`begin_instruction`).

use crate::app_ports::AppSide;
use danywhere_core::dictation_state::OverlayVoice;
use std::sync::Arc;
use std::time::Instant;

use tauri::{AppHandle, Manager};

use danywhere_audio::audio_feedback::{play_feedback_sound, play_feedback_sound_blocking};
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::append_text::AppendKey;
use danywhere_core::delivery::DictationEnd;
use danywhere_core::dictation_context::{
    ContextQuery, EarlierDictations, FrontCapture, SentAsContext,
};
use danywhere_core::dictation_flow::in_progress::{
    DictationInProgress, DictationNote, InProgressBoard,
};
use danywhere_core::dictation_flow::instruction;
use danywhere_core::dictation_flow::instruction::Cut;
use danywhere_core::dictation_flow::ports::{
    CheckWordList, Deliver, History, InProgress, Overlay, PostProcess, Recording, RecordingFault,
    Report, Session, Transcribe,
};
use danywhere_core::dictation_flow::{RecordingSave, TranscriptionOutcome};
use danywhere_core::dictation_key_inserts::ClipboardReason;
use danywhere_core::dictation_snapshot::DictationSnapshot;
use danywhere_core::history_entry::{HistoryEntry, NewEntry};
use danywhere_core::insertion::{InputMethod, PasteOutcome};
use danywhere_core::sound_type::SoundType;
use danywhere_storage::history::HistoryManager;
use danywhere_storage::save_queue::BesideTheText;
// The History's half of the port History (strand A1).
use danywhere_core::events::StreamWorkKind;
use danywhere_core::notices;
use danywhere_core::notices::{Notice, NoticeSource};
use danywhere_core::post_process_place::ServerPostProcess;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::profile_redo::on_its_way::{self, OnItsWay};
use danywhere_core::profile_redo::{ForInsert, MadeWith, Working};
use danywhere_core::profiles::ProfileValues;
use danywhere_core::settings::AppSettings;
use danywhere_core::transcript_text::WordListMatch;
use danywhere_core::transcription_coordinator::FlowStep;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::transcription_result::Transcription;
use danywhere_platform::utils;
use danywhere_platform::window_capture::CaptureSlot;
use danywhere_storage::dictation_history::save_recording_with_note;
use danywhere_transcription::transcription::TranscriptionManager;

/// The ports of one dictation in the app: its session, cancel generation
/// and settings from the snapshot, the managers from the app's state.
#[derive(Clone)]
pub struct AppPorts {
    app: AppHandle,
    rm: Arc<AudioRecordingManager>,
    tm: Arc<TranscriptionManager>,
    hm: Arc<HistoryManager>,
    session: u64,
    cancel_generation: u64,
    /// DanyWhere: the dictation's settings, its profile's values over the
    /// stored ones: its sounds, notices and the warm-up follow them, also
    /// on the paste thread (step 1b of the backend rework).
    settings: AppSettings,
    /// DanyWhere: its wait for a language model, which "Insert" ends
    /// (`danywhere_core::insert_now`).
    waiting: Arc<danywhere_core::insert_now::Waiting>,
}

/// DanyWhere: whose text a paste of this dictation's puts in.
impl danywhere_platform::clipboard::PasteCaller for AppPorts {
    fn waits(&self, limit: std::time::Duration) {
        self.paste_wait_told(limit);
    }

    fn cancelled(&self) -> bool {
        Session::cancelled(self)
    }
}

impl AppPorts {
    /// DanyWhere: the pastes' turn told how long this dictation's wait for
    /// it may still last, or, once it is its own, how long its paste may
    /// take (`danywhere_platform::clipboard`'s `paste_turn`): a step of the
    /// dictation's work, so the keys typed meanwhile stay held that long
    /// (`typed_keys::Keeper::on_step`), whoever holds the turn before it.
    fn paste_wait_told(&self, limit: std::time::Duration) {
        paste_wait_teller(&AppSide::of(&self.app), self.session)(limit);
    }

    pub fn new(app: &AppHandle, snapshot: &DictationSnapshot) -> Self {
        Self {
            app: app.clone(),
            rm: Arc::clone(&app.state::<Arc<AudioRecordingManager>>()),
            tm: Arc::clone(&app.state::<Arc<TranscriptionManager>>()),
            hm: Arc::clone(&app.state::<Arc<HistoryManager>>()),
            session: snapshot.session,
            cancel_generation: snapshot.cancel_generation,
            settings: snapshot.settings.clone(),
            waiting: super::insert_now::waiting(app, snapshot.session),
        }
    }

    /// DanyWhere: the ports of the dictation recording now, before its end
    /// took a snapshot: at the cut for a spoken instruction
    /// ([`begin_instruction`]), with its `settings` then. Its
    /// session and cancel generation are the current ones, so a cancel or a
    /// newer dictation after the cut counts.
    pub fn for_recording(app: &AppHandle, settings: AppSettings) -> Self {
        let rm = Arc::clone(&app.state::<Arc<AudioRecordingManager>>());
        let session = crate::actions::current_recording_session(app);
        Self {
            app: app.clone(),
            cancel_generation: rm.cancel_generation(),
            rm,
            tm: Arc::clone(&app.state::<Arc<TranscriptionManager>>()),
            hm: Arc::clone(&app.state::<Arc<HistoryManager>>()),
            session,
            settings,
            waiting: super::insert_now::waiting(app, session),
        }
    }
}

impl Transcribe for AppPorts {
    fn stop_recording(&self, binding_id: &str) -> Option<Recording> {
        let samples = self.rm.stop_recording(binding_id, self.cancel_generation)?;
        Some(Recording {
            samples,
            input_silent: self.rm.last_input_silent(),
            speech: self.rm.last_heard_speech(),
            timeline: self.rm.last_timeline(),
        })
    }

    fn recording_fault(&self) -> Option<RecordingFault> {
        self.rm.last_recording_fault()
    }

    fn cancel_stream(&self) {
        self.tm.cancel_stream();
    }

    fn may_end_here(&self) -> bool {
        self.tm.may_end_here()
    }

    fn drop_live(&self) -> Option<danywhere_core::history_versions::StepServer> {
        self.tm.drop_live()
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        // DanyWhere: its runs are this dictation's, for the overlay's sign.
        let _runs = self.tm.runs_of_dictation(self.session);
        if load_end_model {
            self.tm
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        self.tm.transcribe_recording(samples, settings)
    }

    fn split_recording(&self, binding_id: &str) -> Option<Recording> {
        let first = self.rm.split_recording(binding_id)?;
        Some(Recording {
            samples: first.samples,
            input_silent: first.input_silent,
            speech: first.speech,
            timeline: first.timeline,
        })
    }

    fn start_sound(&self) -> danywhere_core::dictation_flow::after_start_sound::StartSound {
        self.rm.start_sound()
    }

    fn voice_of_own_sound(
        &self,
        samples: &[f32],
        sound: danywhere_core::sound_type::SoundType,
        place: danywhere_core::dictation_flow::ports::OwnSoundPlace,
        settings: &AppSettings,
    ) -> Option<usize> {
        let played = danywhere_audio::audio_feedback::played_samples(
            &self.app.state::<AppPaths>(),
            settings,
            sound,
        )?;
        danywhere_audio::own_sound::voice_of(samples, &played, place)
    }

    fn own_sound_ms(
        &self,
        sound: danywhere_core::sound_type::SoundType,
        settings: &AppSettings,
    ) -> Option<usize> {
        danywhere_audio::audio_feedback::played_length_ms(
            &self.app.state::<AppPaths>(),
            settings,
            sound,
        )
    }

    fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        let _runs = self.tm.runs_of_dictation(self.session);
        self.tm.transcribe_text_section(samples, settings)
    }

    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        let _runs = self.tm.runs_of_dictation(self.session);
        if load_end_model {
            self.tm
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        self.tm.transcribe_batch(samples, settings)
    }

    fn transcribe_parts(
        &self,
        parts: Vec<Vec<f32>>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Vec<Transcription>> {
        let _runs = self.tm.runs_of_dictation(self.session);
        if load_end_model {
            self.tm
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        self.tm.transcribe_parts(parts, settings)
    }

    fn release_model(&self) {
        self.tm.maybe_unload_immediately("spoken instruction");
    }

    fn why_server_needed(&self, model: &str) -> danywhere_core::server_dictation::ServerNeeded {
        crate::chosen_server::why_not_written(&self.app, &self.tm, model)
    }

    fn runs_speech_here(&self) -> bool {
        self.tm.speech_runs_here()
    }
}

impl PostProcess for AppPorts {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        spoken_instruction: Option<&str>,
        post_process: bool,
        context: &ContextQuery,
    ) -> impl std::future::Future<Output = ProcessedTranscription> + Send {
        // DanyWhere: the server the settings choose, a DanyWhere server's
        // session or a Sharplight server's link, which may post-process
        // instead of the profile's provider (`post_process_place`); a run
        // without a window has none.
        let server = crate::chosen_server::PostProcessServer::of(&self.app, settings);
        // DanyWhere: the overlay's ➤ names the profile's provider once it
        // takes over from the server, while this dictation has the overlay.
        let (app, session) = (self.app.clone(), self.session);
        let way_back: crate::actions::WayBack =
            Box::new(move || crate::dictation_place::fell_back(&app, session));
        // DanyWhere: the app's ChatGPT session, for ChatGPT's plan.
        let plan = crate::post_process_signin::app_side::plan_session(&self.app);
        async move {
            post_process_dictation(
                server
                    .as_ref()
                    .map(crate::chosen_server::PostProcessServer::port),
                plan.as_ref(),
                &BesideTheText(Arc::clone(&self.hm)),
                settings,
                transcription,
                spoken_instruction,
                post_process,
                context,
                Some(way_back),
            )
            .await
        }
    }
}

impl CheckWordList for AppPorts {
    fn check_word_list(
        &self,
        settings: &AppSettings,
        asker: &danywhere_core::word_list_check::Asker,
        text: &str,
        candidates: &[WordListMatch],
    ) -> impl std::future::Future<
        Output = Result<Vec<WordListMatch>, danywhere_core::word_list_check::CheckFailed>,
    > + Send {
        // DanyWhere: the server the settings choose, where the check asks
        // it (`word_list_check::whom`), over the way its post-processing
        // takes; a run without a window has none.
        let server = crate::app_ports::word_list_check::server_for(&self.app, settings, asker);
        // DanyWhere: the app's ChatGPT session, for ChatGPT's plan.
        let plan = crate::post_process_signin::app_side::plan_session(&self.app);
        async move {
            danywhere_core::word_list_check::check_by(
                &crate::app_ports::word_list_check::LlmProvider::new(plan),
                server
                    .as_ref()
                    .map(crate::chosen_server::PostProcessServer::port),
                settings,
                asker,
                text,
                candidates,
            )
            .await
        }
    }

    fn check_server_offer(&self) -> Option<danywhere_core::post_process_place::ServerOffer> {
        crate::app_ports::word_list_check::server_offer(&self.app, &self.settings)
    }

    fn name_check_failure_due(
        &self,
        kind: danywhere_core::word_check_failure::FailureKind,
        now: i64,
    ) -> bool {
        self.app
            .try_state::<danywhere_core::dictation_state::DictationState>()
            .is_none_or(|state| state.name_check_told().due(kind, now))
    }
}

impl AppPorts {
    /// DanyWhere: `job` for History's queue, which counts from now on as
    /// work an update's restart waits for.
    fn as_work(&self, job: Box<dyn FnOnce() + Send>) -> Box<dyn FnOnce() + Send> {
        let work = self
            .app
            .try_state::<danywhere_core::updates::install::AppWork>()
            .and_then(|work| work.begin());
        Box::new(move || {
            let _work = work;
            job();
        })
    }
}

impl History for AppPorts {
    fn save_recording(&self, samples: Vec<f32>, note: DictationNote) -> (String, RecordingSave) {
        save_recording_with_note(self.hm.recordings_dir(), samples, note)
    }

    fn discard_recording(&self, file_name: &str) {
        self.hm.discard_recording(file_name);
    }

    fn keep_note(&self, file_name: &str, note: &DictationNote) {
        if let Err(e) = self.hm.keep_note(file_name, note) {
            log::warn!("Couldn't keep the note of {file_name} until its entry is saved: {e}");
        }
    }

    fn for_history(&self, job: Box<dyn FnOnce() + Send>) {
        self.hm.save_queue().push(self.as_work(job));
    }

    fn jobs_for_history(&self) -> u64 {
        self.hm.save_queue().handed_over()
    }

    /// DanyWhere: the limits of what History keeps after it, beside
    /// everything a text may wait for.
    fn save_entry(&self, new: NewEntry<'_>) -> anyhow::Result<Option<HistoryEntry>> {
        let saved = self.hm.save_new_entry(new)?;
        if saved.is_some() {
            let history = Arc::clone(&self.hm);
            let limits = self.as_work(Box::new(move || history.apply_limits()));
            self.hm.save_queue().push_last(limits);
        }
        Ok(saved)
    }

    fn record_entry_delivered(
        &self,
        entry_id: i64,
        delivered: &danywhere_core::dictation_record::RecordedDelivery,
    ) -> anyhow::Result<()> {
        self.hm.record_entry_delivered(entry_id, delivered)
    }

    fn remember(&self, made: MadeWith) {
        super::dictation_state(&self.app)
            .last_dictation()
            .remember(made);
    }
}

/// DanyWhere: the dictation in progress goes onto the app's board, for a
/// page that opens later, and to History's page as a typed event.
impl InProgress for AppPorts {
    fn show_in_progress(&self, dictation: &DictationInProgress) {
        if let Some(board) = self.app.try_state::<InProgressBoard>() {
            board.show(dictation);
        }
        tell_in_progress(&self.app, Some(dictation.clone()));
    }

    fn end_in_progress(&self, file_name: &str) {
        let ended = self
            .app
            .try_state::<InProgressBoard>()
            .is_some_and(|board| board.end(file_name));
        if ended {
            tell_in_progress(&self.app, None);
        }
    }
}

/// Tells History's page which dictation is in progress now.
fn tell_in_progress(app: &AppHandle, dictation: Option<DictationInProgress>) {
    use tauri_specta::Event;
    let event = crate::app_events::DictationInProgressChanged { dictation };
    if let Err(e) = event.emit(app) {
        log::warn!("Failed to send DictationInProgressChanged: {e}");
    }
}

impl Deliver for AppPorts {
    fn insert_service_available(&self) -> bool {
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE
    }

    fn delivery_turn(&self) -> Option<&danywhere_core::end_run::DeliveryTurn> {
        self.app
            .try_state::<danywhere_core::dictation_state::DictationState>()
            .map(|state| state.inner().delivery_turn())
    }

    fn app_in_front(&self) -> Option<String> {
        danywhere_platform::window_capture::frontmost_app(&AppSide::of(&self.app))
            .map(|(_, name)| danywhere_core::dictation_context::clean_app_name(&name))
            .filter(|name| !name.trim().is_empty())
    }

    fn copies_instead_of_pasting(&self, session: u64) -> bool {
        crate::app_dictation_keys::copies_instead_of_pasting(&self.app, session)
    }

    fn call_waiting(&self) -> bool {
        self.app
            .try_state::<danywhere_platform::insert_service::WaitSlot>()
            .is_some_and(|slot| danywhere_platform::insert_service::call_waiting(&slot))
    }

    fn redo_for_app_in_front(
        &self,
        dictation: &OnItsWay,
        show: &dyn Fn(Working),
    ) -> Option<ForInsert> {
        let _runs = self.tm.runs_of_dictation(self.session);
        let (insert, to_store) = on_its_way::for_insert_on_its_way(
            &AppSide::of(&self.app),
            dictation,
            &self.settings,
            show,
        );
        // DanyWhere: after the entry itself, which may still wait.
        if let Some(to_store) = to_store {
            let app = self.app.clone();
            self.for_history(Box::new(move || to_store.store(&AppSide::of(&app))));
        }
        insert
    }

    fn apply_hook(&self, text: String) -> impl std::future::Future<Output = String> + Send {
        let data_dir = self.app.state::<AppPaths>().data_dir().ok();
        danywhere_platform::transcription_hook::apply(data_dir, text)
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, danywhere_core::insertion::InsertError> {
        // DanyWhere: a debug build's door notes the paste instead
        // (`shortcut::door::paste_noted`).
        #[cfg(debug_assertions)]
        if crate::shortcut::door::paste_noted(
            &self.app,
            crate::shortcut::door::Pasted::Text {
                chars: text.chars().count(),
                append_chars: append_text.chars().count(),
            },
        ) {
            return Ok(PasteOutcome::Pasted);
        }
        utils::paste_with_values(
            text,
            super::platform::host(&self.app),
            values,
            append_text,
            self,
        )
    }

    fn paste_append(
        &self,
        values: Option<ProfileValues>,
        append_text: &str,
        window: Option<danywhere_core::own_keys::FrontWindow>,
        after: danywhere_core::own_keys::After,
    ) -> Result<PasteOutcome, danywhere_core::insertion::InsertError> {
        #[cfg(debug_assertions)]
        if crate::shortcut::door::paste_noted(
            &self.app,
            crate::shortcut::door::Pasted::Append {
                chars: append_text.chars().count(),
            },
        ) {
            return Ok(PasteOutcome::Pasted);
        }
        danywhere_platform::clipboard::paste_append_with_values(
            super::platform::host(&self.app),
            values,
            append_text,
            window,
            after,
            self,
        )
    }

    fn typed_keys(&self) -> Option<Arc<dyn danywhere_core::typed_keys::TypedKeys>> {
        crate::shortcut::typed_keys::of(&self.app)
            .map(|keys| keys as Arc<dyn danywhere_core::typed_keys::TypedKeys>)
    }

    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        danywhere_platform::clipboard::leave_on_clipboard(&AppSide::of(&self.app), text, &|limit| {
            self.paste_wait_told(limit)
        })
    }

    fn text_pieces_over(
        &self,
        used: &danywhere_core::context_collection::listing::PiecesUsed<'_>,
        outcome: danywhere_core::context_collection::Outcome,
    ) {
        if let Some(collection) = self
            .app
            .try_state::<Arc<danywhere_core::context_collection::ContextCollection>>()
        {
            danywhere_core::context_collection::listing::pieces_over(
                &collection,
                used,
                outcome,
                &AppSide::of(&self.app),
            );
        }
    }

    fn deliver_to_waiting_call(&self, text: &str) -> bool {
        self.app
            .try_state::<danywhere_platform::insert_service::WaitSlot>()
            .is_some_and(|slot| {
                danywhere_platform::insert_service::deliver_to_waiting_call(&slot, text)
            })
    }

    fn field_waiting(&self) -> bool {
        super::dictation_state(&self.app).field().waiting()
    }

    fn deliver_to_field(&self, text: Option<String>) {
        super::dictation_state(&self.app)
            .field()
            .deliver(&AppSide::of(&self.app), text);
    }

    fn put_on_clipboard_if_requested(&self, session: u64, text: &str) -> Option<ClipboardReason> {
        crate::app_dictation_keys::put_on_clipboard_if_requested(&self.app, session, text)
    }

    fn input_method(&self) -> Arc<dyn InputMethod> {
        danywhere_platform::input_method::current()
    }

    fn key_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
        danywhere_platform::own_keys_out::front_window()
    }

    fn insertion_place(&self) -> danywhere_core::insertion_place::InsertionPlace {
        danywhere_platform::insertion_place::now()
    }

    fn press_keys(
        &self,
        keys: Vec<AppendKey>,
        window: Option<danywhere_core::own_keys::FrontWindow>,
        after: danywhere_core::own_keys::After,
    ) -> Result<(), String> {
        #[cfg(debug_assertions)]
        if crate::shortcut::door::paste_noted(
            &self.app,
            crate::shortcut::door::Pasted::Keys { count: keys.len() },
        ) {
            return Ok(());
        }
        danywhere_platform::clipboard::press_keys(
            &super::platform::host(&self.app),
            keys,
            window,
            after,
            self,
        )
    }

    fn app_to_restart_for_input_method(&self) -> Option<String> {
        danywhere_core::insertion::app_to_restart(
            &*self.input_method(),
            danywhere_platform::window_capture::other_frontmost_app(),
        )
    }
}

impl AppPorts {
    /// What [`Report::overlay`] does once it is this dictation's turn.
    fn change_overlay(&self, overlay: Overlay) {
        match overlay {
            Overlay::Working {
                working,
                streaming: true,
            } => self.tm.emit_stream_working(match working {
                Working::Transcribing => StreamWorkKind::Transcribing,
                Working::PostProcessing => StreamWorkKind::Polishing,
            }),
            Overlay::Working {
                working: Working::Transcribing,
                streaming: false,
            } => crate::overlay::show_transcribing_overlay(&self.app),
            Overlay::Working {
                working: Working::PostProcessing,
                streaming: false,
            } => crate::overlay::show_processing_overlay(&self.app),
            Overlay::Hide => crate::overlay::hide_recording_overlay(&self.app),
            Overlay::TextComplete => crate::app_ports::dictation_state(&self.app)
                .text_on_screen()
                .complete(Instant::now()),
            Overlay::Instruction { text_ready, heard } => {
                crate::overlay::set_dictation_instruction(
                    &self.app,
                    Some(crate::overlay::DictationInstruction { text_ready, heard }),
                )
            }
            Overlay::AfterDictation(after) => {
                crate::app_delivery::finish_overlay_after_dictation(&self.app, after)
            }
            Overlay::OnClipboard(reason) => crate::app_dictation_keys::show_on_clipboard_notice(
                &self.app,
                &self.settings,
                &reason,
            ),
        }
    }
}

impl Report for AppPorts {
    fn overlay(&self, overlay: Overlay) {
        // DanyWhere: only while this dictation is the newest session, in
        // one step with the next one's begin (`overlay_turn`).
        let state = super::dictation_state(&self.app);
        if state
            .sessions()
            .if_current(self.session, || self.change_overlay(overlay))
            .is_none()
        {
            log::debug!("A newer session has the overlay; this dictation leaves it alone");
        }
    }

    fn stop_sound(&self) {
        self.rm.remove_mute();
        play_feedback_sound(
            &self.app.state::<AppPaths>(),
            &self.settings,
            SoundType::Stop,
        );
    }

    fn instruction_sound(&self) {
        if !danywhere_audio::audio_feedback::feedback_on(&self.settings) {
            return;
        }
        let paths = self.app.state::<AppPaths>().inner().clone();
        let settings = self.settings.clone();
        let rm = Arc::clone(&self.rm);
        // Not on the key's thread: the sound waits for its end before the
        // mute comes back.
        let spawned = std::thread::Builder::new()
            .name("instruction-sound".into())
            .spawn(move || {
                rm.lift_mute();
                let _ = play_feedback_sound_blocking(&paths, &settings, SoundType::Instruction);
                rm.put_mute_back();
            });
        if let Err(error) = spawned {
            log::warn!("Can't play the instruction sound: {error}");
        }
    }

    fn sends_context(&self, sends: bool) {
        danywhere_core::send_context::decide_at_stop(&AppSide::of(&self.app), sends);
    }

    fn not_set_up_told(&self) {
        let noted = crate::settings_store::update_settings(&self.app, |settings| {
            if danywhere_core::not_set_up_notice::note_told(settings) {
                Ok(())
            } else {
                Err("told before".to_string())
            }
        });
        if noted.is_ok() {
            log::debug!("Post-processing isn't set up: said so once");
        }
    }

    fn collected_context(
        &self,
        session: u64,
        goes: danywhere_core::collected_pill::Goes,
        taken: Option<danywhere_core::context_collection::Tallies>,
    ) {
        super::dictation_state(&self.app).collected_pill().decide(
            &AppSide::of(&self.app),
            session,
            goes,
            taken,
        );
    }

    fn text_decided(&self, session: u64, post_process: bool) {
        crate::dictation_place::text_decided(&self.app, session, post_process);
    }

    fn name_check_decided(
        &self,
        session: u64,
        asks: bool,
        written: Option<&danywhere_core::history_versions::StepServer>,
    ) {
        crate::dictation_place::name_check_decided(&self.app, session, asks, written);
    }

    fn sign_held(&self, session: u64) {
        crate::dictation_place::sign_held(&self.app, session);
    }

    fn sign_let_go(&self, session: u64) {
        crate::dictation_place::sign_let_go(&self.app, session);
    }

    fn sound_after_dictation(&self, end: DictationEnd) {
        crate::app_delivery::play_sound_after_dictation(&self.app, &self.settings, end);
    }

    fn after_text_inserted(&self) {
        danywhere_platform::window_capture::ask_pending_consent();
    }

    // DanyWhere: whether a notice goes on the overlay, and whether a success
    // ends the notice, is decided for this dictation's session in one place
    // (`overlay_turn`), whichever the flow asked for.
    fn raise(&self, notice: Notice) {
        super::dictation_state(&self.app).sessions().raise_for(
            self.session,
            notice,
            &AppVoice(&self.app),
        );
    }

    fn raise_without_overlay(&self, notice: Notice) {
        self.raise(notice);
    }

    fn clear_notice(&self) {
        super::dictation_state(&self.app)
            .sessions()
            .clear_for(self.session, &AppVoice(&self.app));
    }

    fn complete(&self, outcome: TranscriptionOutcome, sample_count: usize, stop_time: Instant) {
        crate::actions::emit_transcription_complete(&self.app, outcome, sample_count, stop_time);
    }
}

impl Session for AppPorts {
    fn warm_up_post_processing(&self) {
        // DanyWhere: a server that post-processes the dictation reads ahead
        // instead, or has nothing read ahead (`model_warmup::start_through`).
        let server = crate::chosen_server::PostProcessServer::of(&self.app, &self.settings);
        crate::model_warmup::start_through(
            server
                .as_ref()
                .map(crate::chosen_server::PostProcessServer::port),
            &self.settings,
            true,
        );
    }

    fn cancelled(&self) -> bool {
        // DanyWhere: once its text is on its way in, a cancel of the next
        // dictation isn't this one's (`insert_now`).
        self.waiting
            .cancelled_or(|| self.rm.was_cancelled_since(self.cancel_generation))
    }

    fn owns_ui(&self) -> bool {
        crate::actions::current_recording_session(&self.app) == self.session
    }

    fn begin_window_capture(&self, settings: &AppSettings) {
        if let Some(slot) = self.app.try_state::<Arc<CaptureSlot>>() {
            danywhere_platform::window_capture::begin_capture(
                &slot,
                settings,
                self.session,
                AppSide::of(&self.app),
            );
        }
    }

    fn take_window(&self) -> FrontCapture {
        self.app
            .try_state::<Arc<CaptureSlot>>()
            .map(|slot| danywhere_platform::window_capture::take_capture(&slot, self.session))
            .unwrap_or_default()
    }

    fn spawn_paste(&self, run: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("paste".into())
            .spawn(run)
            .map(|_| ())
    }

    fn step(&self, step: FlowStep) {
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.flow_step(step);
        }
    }

    fn work_step(&self, session: u64, limit: std::time::Duration) {
        danywhere_core::surface::Surface::work_step(&AppSide::of(&self.app), Some(session), limit);
    }

    fn insert_waiting(&self) -> Arc<danywhere_core::insert_now::Waiting> {
        Arc::clone(&self.waiting)
    }

    fn inserting(&self) {
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.inserting();
        }
    }

    fn inserted(&self) {
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.inserted();
        }
    }

    /// Finishes the transcription pipeline, including immediate model
    /// unloading on early exits.
    fn finished(&self) {
        // DanyWhere: the dictation's own profile ends with it, before the
        // coordinator may start the next one.
        self.app
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .end();
        // DanyWhere: a field that still waits (cancelled, nothing recorded)
        // hears that nothing came, so its button doesn't stay on.
        super::dictation_state(&self.app)
            .field()
            .end_unanswered(&AppSide::of(&self.app));
        self.tm.maybe_unload_immediately("transcription session");
        // DanyWhere: a dictation that delivers nothing lets the typed keys
        // out now (`shortcut::typed_keys`).
        if let Some(typed) = crate::shortcut::typed_keys::of(&self.app) {
            typed.on_finished(self.session);
        }
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.finished(self.session);
        }
        // The pipeline just freed its large transient buffers (captured PCM,
        // WAV copy, engine scratch); hand the cached pages back to the OS so
        // they don't sit in malloc arenas until they get swapped out (#1792).
        danywhere_transcription::memory::trim_freed_memory();
    }
}

/// Post-processes a dictation's transcription with `settings`, with earlier
/// dictations from `history` as context when `context` asks for them. The
/// app's post-processing port; it needs no app. DanyWhere: `history` is
/// History as the text's way asks it, without waiting for its database
/// (`danywhere_storage::save_queue::BesideTheText`). `server` is the
/// DanyWhere server the app holds a session with, which post-processes
/// instead where the settings say so (`post_process_place`); `None`: none.
/// `plan` is the app's ChatGPT session, for ChatGPT's plan (`None`: none).
/// `way_back` is told when the profile's provider takes over from a server
/// that didn't post-process (`actions::process_transcription_through`).
// Two arguments more than Clippy likes: the ChatGPT session and the way
// back's hook join the seven.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn post_process_dictation(
    server: Option<&dyn ServerPostProcess>,
    plan: Option<&crate::post_process_signin::session::PlanSession>,
    history: &dyn crate::actions::HistoryAsked,
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    context: &ContextQuery,
    way_back: Option<crate::actions::WayBack>,
) -> ProcessedTranscription {
    // DanyWhere: what became of the context, once it is looked for: how many
    // earlier dictations went along and from where, or why none did, for
    // History's entry.
    let mut context_outcome = None;
    let mut processed = crate::actions::process_transcription_through(
        server,
        plan,
        Some(history as &dyn SentAsContext),
        settings,
        transcription,
        spoken_instruction,
        post_process,
        context.dictation_language.as_deref(),
        |instructions| {
            let found = danywhere_core::collected_context::context_found_with_pieces(
                Some(history as &dyn EarlierDictations),
                settings,
                instructions,
                context,
                transcription,
                spoken_instruction,
            );
            context_outcome = found.outcome;
            found.block
        },
        way_back,
    )
    .await;
    processed.context_outcome =
        context_outcome.and_then(|outcome| outcome.as_it_went(&processed.context_entry_ids));
    processed
}

/// For strand Z2's coordinator, when an instruction key is pressed during a
/// recording (see the module's head): cuts the recording of `binding_id`
/// (the running recording's start binding) for the instruction of
/// `instruction_key_id`. `settings` are the dictation's now
/// (`app_profiles::CurrentDictation`). `false`: nothing to cut. Never on
/// Linux for now.
pub fn begin_instruction(
    app: &tauri::AppHandle,
    settings: AppSettings,
    binding_id: &str,
    instruction_key_id: &str,
    pressed_at: std::time::Instant,
) -> bool {
    let streaming = app
        .state::<Arc<danywhere_transcription::transcription::TranscriptionManager>>()
        .is_streaming();
    let ports = AppPorts::for_recording(app, settings.clone());
    let values = ProfileValues::from_settings(&settings);
    let session = crate::actions::current_recording_session(app);
    let sends_context =
        instruction::sends_context_at_the_cut(&settings, &values, instruction_key_id);
    let sends_collected =
        instruction::sends_collected_at_the_cut(&settings, &values, instruction_key_id);
    let cut = instruction::begin(
        &ports,
        super::dictation_state(app).instruction(),
        Cut {
            session,
            binding_id,
            key_id: instruction_key_id,
            pressed_at,
            use_streaming_overlay: danywhere_core::dictation_snapshot::should_use_streaming_overlay(
                settings.overlay_style,
                streaming,
            ),
            settings,
            sends_context,
            sends_collected,
        },
    );
    cut
}

/// DanyWhere: the recording that just started under `binding_id` is the
/// spoken instruction from its first moment (a workflow's exit at rest
/// that takes A8, `dictation_flow::instruction::begin_from_rest`).
/// `settings` are the dictation's now (`app_profiles::CurrentDictation`),
/// `pieces` the rule of the exit that started it
/// (`workflow::decide::pieces_at_instruction_start`).
/// `false`: an instruction waits for this recording already.
pub fn begin_from_rest(
    app: &tauri::AppHandle,
    settings: AppSettings,
    binding_id: &str,
    pieces: &danywhere_core::workflow::Pieces,
) -> bool {
    let ports = AppPorts::for_recording(app, settings.clone());
    let values = ProfileValues::from_settings(&settings);
    instruction::begin_from_rest(
        &ports,
        super::dictation_state(app).instruction(),
        instruction::FromRest {
            session: crate::actions::current_recording_session(app),
            binding_id,
            goes: instruction::goes_from_rest(&values, pieces),
        },
    )
}

/// The app's notices and overlay as a dictation's end reaches them
/// (`overlay_turn`).
struct AppVoice<'a>(&'a AppHandle);

impl OverlayVoice for AppVoice<'_> {
    fn raise(&self, notice: Notice) {
        notices::raise(&AppSide::of(self.0), notice);
    }

    fn raise_without_overlay(&self, notice: Notice) {
        notices::raise_without_overlay(&AppSide::of(self.0), notice);
    }

    fn clear_notice(&self) {
        notices::clear(&AppSide::of(self.0), NoticeSource::Dictation);
    }

    fn overlay_taken(&self) -> bool {
        recording(self.0) || crate::overlay::is_session_showing()
    }
}

/// The overlay was hidden: an older dictation's notice that a newer
/// session kept from it shows there now, while no recording runs and the
/// notice is still active.
pub fn overlay_hidden(app: &AppHandle) {
    let Some(state) = app.try_state::<danywhere_core::dictation_state::DictationState>() else {
        return;
    };
    let Some(owed) = state.sessions().overlay_free(recording(app)) else {
        return;
    };
    let side = AppSide::of(app);
    let still = notices::active(danywhere_core::notices::NoticeStoreHost::notice_store(
        &side,
    ))
    .into_iter()
    .any(|notice| notice == owed);
    if still {
        crate::overlay::show_overlay_notice(app, &owed);
    }
}

/// Whether the microphone records now.
pub(crate) fn recording(app: &AppHandle) -> bool {
    app.try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|recorder| recorder.is_recording())
}

/// DanyWhere: what tells the keeper of a dictation's wait for the pastes'
/// turn, as a step of its recording session `session`
/// ([`AppPorts::paste_wait_told`]).
fn paste_wait_teller<S: danywhere_core::surface::Surface + ?Sized>(
    surface: &S,
    session: u64,
) -> impl Fn(std::time::Duration) + '_ {
    move |limit| surface.work_step(Some(session), limit)
}

#[cfg(test)]
mod tests {
    use super::paste_wait_teller;
    use danywhere_core::surface::testing::{RecordingSurface, ToldStep};
    use danywhere_platform::clipboard::{PasteLock, Waits};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    // A dictation's paste waits behind another holder of the pastes' turn
    // through the app's teller: its keeper hears the wait (the holder's
    // 2 s and the wait beyond, less what passed) and then the paste's own
    // limit, each as a step of the dictation's own session, never another
    // one's nor none.
    #[test]
    fn a_dictation_s_wait_for_the_pastes_turn_is_told_as_a_step_of_its_own_session() {
        let waits = Waits {
            at_least: Duration::from_millis(100),
            beyond: Duration::from_millis(100),
        };
        let lock = Arc::new(PasteLock::new());
        let (taken, is_taken) = mpsc::channel();
        let holder = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(2), waits, &|_| {}).unwrap();
                taken.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(200));
            })
        };
        is_taken.recv().unwrap();
        let surface = RecordingSurface::default();
        let told = paste_wait_teller(&surface, 7);
        drop(lock.take(Duration::from_secs(1), waits, &told).unwrap());
        holder.join().unwrap();
        let steps = surface.told_steps();
        assert_eq!(steps.len(), 2, "{steps:?}");
        let ToldStep::Own(session, waited) = steps[0];
        assert_eq!(session, Some(7), "{steps:?}");
        assert!(
            waited <= Duration::from_millis(2100) && waited >= Duration::from_millis(1800),
            "{steps:?}"
        );
        assert_eq!(steps[1], ToldStep::Own(Some(7), Duration::from_secs(1)));
    }
}

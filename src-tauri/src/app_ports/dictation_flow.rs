//! DanyWhere: the app's side of the ports of a dictation's end
//! (`dictation_flow::ports`), over the `AppHandle` and its managers. Each
//! method is what the end of a dictation called inline before it went
//! through ports. Moved here from `dictation_flow` in step 1g of the backend
//! rework, with what else the flow needs of the app: post-processing with
//! History as context, saving a recording, and the cut for a spoken
//! instruction (`begin_instruction`).

use crate::app_ports::AppSide;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use tauri::{AppHandle, Manager};

use crate::app_paths::AppPaths;
use crate::append_text::AppendKey;
use crate::audio_feedback::{play_feedback_sound, play_feedback_sound_blocking, SoundType};
use crate::delivery::DictationEnd;
use crate::dictation_context::{CapturedApp, ContextQuery, WordReplacement};
use crate::dictation_flow::instruction::{self, Cut};
use crate::dictation_flow::ports::{
    CheckWordList, Deliver, History, Overlay, PostProcess, Recording, Report, Session, Transcribe,
};
use crate::dictation_flow::{RecordingSave, TranscriptionOutcome};
use crate::dictation_key_inserts::ClipboardReason;
use crate::dictation_snapshot::DictationSnapshot;
use crate::history_entry::{EntrySelection, HistoryEntry, SpokenInstruction, TranscribedWith};
use crate::history_versions::PostProcessed;
use crate::insertion::{InputMethod, PasteOutcome};
use crate::managers::audio::AudioRecordingManager;
use crate::managers::history::HistoryManager;
use crate::managers::transcription::{StreamWorkKind, TranscriptionManager};
use crate::notices::{self, Notice, NoticeSource};
use crate::post_processing::ProcessedTranscription;
use crate::profile_redo::{ForInsert, MadeWith, Working};
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::text_selection::{Collapsed, CursorAtEnd, SelectedText, SelectionAnchor};
use crate::transcript_text::WordListMatch;
use crate::transcription_result::Transcription;
use crate::tray::set_tray_state;
use crate::tray_state::TrayIconState;
use crate::utils;
use crate::TranscriptionCoordinator;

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
}

impl AppPorts {
    pub fn new(app: &AppHandle, snapshot: &DictationSnapshot) -> Self {
        Self {
            app: app.clone(),
            rm: Arc::clone(&app.state::<Arc<AudioRecordingManager>>()),
            tm: Arc::clone(&app.state::<Arc<TranscriptionManager>>()),
            hm: Arc::clone(&app.state::<Arc<HistoryManager>>()),
            session: snapshot.session,
            cancel_generation: snapshot.cancel_generation,
            settings: snapshot.settings.clone(),
        }
    }

    /// DanyWhere: the ports of the dictation recording now, before its end
    /// took a snapshot: at the cut for a spoken instruction
    /// ([`begin_instruction`]), with its `settings` then. Its
    /// session and cancel generation are the current ones, so a cancel or a
    /// newer dictation after the cut counts.
    pub fn for_recording(app: &AppHandle, settings: AppSettings) -> Self {
        let rm = Arc::clone(&app.state::<Arc<AudioRecordingManager>>());
        Self {
            app: app.clone(),
            cancel_generation: rm.cancel_generation(),
            rm,
            tm: Arc::clone(&app.state::<Arc<TranscriptionManager>>()),
            hm: Arc::clone(&app.state::<Arc<HistoryManager>>()),
            session: crate::actions::current_recording_session(app),
            settings,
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
        })
    }

    fn cancel_stream(&self) {
        self.tm.cancel_stream();
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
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
        })
    }

    fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        self.tm.transcribe_text_section(samples, settings)
    }

    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        if load_end_model {
            self.tm
                .load_wanted_model_after_current(&settings.selected_model, true);
        }
        self.tm.transcribe_batch(samples, settings)
    }

    fn release_model(&self) {
        self.tm.maybe_unload_immediately("spoken instruction");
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
        post_process_dictation(
            &self.hm,
            settings,
            transcription,
            spoken_instruction,
            post_process,
            context,
        )
    }
}

impl CheckWordList for AppPorts {
    fn check_word_list(
        &self,
        settings: &AppSettings,
        text: &str,
        candidates: &[WordListMatch],
    ) -> impl std::future::Future<Output = Result<Vec<WordListMatch>, String>> + Send {
        crate::word_list_check::check(
            &crate::app_ports::word_list_check::LlmProvider,
            settings,
            text,
            candidates,
        )
    }
}

impl History for AppPorts {
    fn save_recording(&self, samples: Vec<f32>) -> (String, RecordingSave) {
        save_recording_in_background(self.hm.recordings_dir(), samples)
    }

    fn save_entry(
        &self,
        file_name: String,
        transcription_text: String,
        post_process_requested: bool,
        post_processed: Option<PostProcessed>,
        made_with: TranscribedWith,
        instruction: Option<SpokenInstruction>,
    ) -> anyhow::Result<HistoryEntry> {
        self.hm.save_entry_with_instruction(
            file_name,
            transcription_text,
            post_process_requested,
            post_processed,
            made_with,
            instruction,
        )
    }

    fn record_entry_context(
        &self,
        entry_id: i64,
        window: Option<&CapturedApp>,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()> {
        self.hm
            .record_entry_context(entry_id, window, word_replacements, context_entry_ids)
    }

    fn record_entry_selection(
        &self,
        entry_id: i64,
        selection: &EntrySelection,
    ) -> anyhow::Result<()> {
        self.hm.record_entry_selection(entry_id, selection)
    }

    fn entry(&self, entry_id: i64) -> Option<HistoryEntry> {
        entry_in(&self.hm, entry_id)
    }

    fn remember(&self, made: MadeWith) {
        super::dictation_state(&self.app)
            .last_dictation()
            .remember(made);
    }
}

impl Deliver for AppPorts {
    fn insert_service_available(&self) -> bool {
        crate::delivery::INSERT_SERVICE_AVAILABLE
    }

    fn copies_instead_of_pasting(&self, session: u64) -> bool {
        crate::app_dictation_keys::copies_instead_of_pasting(&self.app, session)
    }

    fn call_waiting(&self) -> bool {
        crate::insert_service::call_waiting()
    }

    fn redo_for_app_in_front(
        &self,
        entry: &HistoryEntry,
        show: &dyn Fn(Working),
    ) -> Option<ForInsert> {
        crate::profile_redo::for_insert(&AppSide::of(&self.app), entry, &self.settings, show)
    }

    fn apply_hook(&self, text: String) -> impl std::future::Future<Output = String> + Send {
        let data_dir = self.app.state::<AppPaths>().data_dir().ok();
        crate::transcription_hook::apply(data_dir, text)
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, String> {
        utils::paste_with_values(text, self.app.clone(), values, append_text)
    }

    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        crate::clipboard::leave_on_clipboard(&self.app, text)
    }

    fn deliver_to_waiting_call(&self, text: &str) -> bool {
        crate::insert_service::deliver_to_waiting_call(text)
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
        crate::input_method::current()
    }

    fn press_keys(&self, keys: Vec<AppendKey>) -> Result<(), String> {
        crate::clipboard::press_keys(&self.app, keys)
    }

    fn app_to_restart_for_input_method(&self) -> Option<String> {
        crate::input_method::app_to_restart(
            &*self.input_method(),
            crate::window_capture::frontmost_app(),
        )
    }

    fn cursor_at_end(&self, anchor: Option<&SelectionAnchor>) -> CursorAtEnd {
        crate::selected_text::cursor_at_end(anchor)
    }

    fn collapse_selection(&self, anchor: Option<&SelectionAnchor>) -> Collapsed {
        crate::selected_text::collapse_to_end(&self.app, anchor)
    }

    fn selection_app_in_front(&self, anchor: Option<&SelectionAnchor>) -> bool {
        crate::selected_text::read_app_in_front(anchor)
    }
}

impl Report for AppPorts {
    fn tray(&self, state: TrayIconState) {
        set_tray_state(&self.app, state);
    }

    fn overlay(&self, overlay: Overlay) {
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
            } => utils::show_transcribing_overlay(&self.app),
            Overlay::Working {
                working: Working::PostProcessing,
                streaming: false,
            } => utils::show_processing_overlay(&self.app),
            Overlay::Hide => utils::hide_recording_overlay(&self.app),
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

    fn stop_sound(&self) {
        self.rm.remove_mute();
        play_feedback_sound(&self.app, &self.settings, SoundType::Stop);
    }

    fn instruction_sound(&self) {
        if !crate::audio_feedback::feedback_on(&self.settings) {
            return;
        }
        let app = self.app.clone();
        let settings = self.settings.clone();
        let rm = Arc::clone(&self.rm);
        // Not on the key's thread: the sound waits for its end before the
        // mute comes back.
        let spawned = std::thread::Builder::new()
            .name("instruction-sound".into())
            .spawn(move || {
                rm.lift_mute();
                play_feedback_sound_blocking(&app, &settings, SoundType::Instruction);
                rm.put_mute_back();
            });
        if let Err(error) = spawned {
            log::warn!("Can't play the instruction sound: {error}");
        }
    }

    fn sends_context(&self, sends: bool) {
        crate::send_context::decide_at_stop(&AppSide::of(&self.app), sends);
    }

    fn sound_after_dictation(&self, end: DictationEnd) {
        crate::app_delivery::play_sound_after_dictation(&self.app, &self.settings, end);
    }

    fn after_text_inserted(&self) {
        crate::window_capture::ask_pending_consent();
    }

    fn raise(&self, notice: Notice) {
        notices::raise(&AppSide::of(&self.app), notice);
    }

    fn raise_without_overlay(&self, notice: Notice) {
        notices::raise_without_overlay(&AppSide::of(&self.app), notice);
    }

    fn clear_notice(&self) {
        notices::clear(&AppSide::of(&self.app), NoticeSource::Dictation);
    }

    fn complete(&self, outcome: TranscriptionOutcome, sample_count: usize, stop_time: Instant) {
        crate::actions::emit_transcription_complete(&self.app, outcome, sample_count, stop_time);
    }
}

impl Session for AppPorts {
    fn can_read_windows(&self, settings: &AppSettings) -> bool {
        crate::accessibility::state(settings).can_read_windows()
    }

    fn warm_up_post_processing(&self) {
        crate::model_warmup::start(&self.settings, true);
    }

    fn cancelled(&self) -> bool {
        self.rm.was_cancelled_since(self.cancel_generation)
    }

    fn owns_ui(&self) -> bool {
        crate::actions::current_recording_session(&self.app) == self.session
    }

    fn begin_window_capture(&self, settings: &AppSettings) {
        crate::window_capture::begin_capture(settings, self.session);
    }

    fn take_window(&self) -> Option<CapturedApp> {
        crate::window_capture::take_capture(self.session)
    }

    fn take_selection(&self) -> impl std::future::Future<Output = Option<SelectedText>> + Send {
        let session = self.session;
        async move {
            // It waits up to `selected_text::TAKE_LIMIT`: not on a worker of
            // the async runtime.
            crate::runtime::spawn_blocking(move || crate::selected_text::take(session))
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Taking the dictation's selection failed: {e}");
                    None
                })
        }
    }

    fn discard_selection(&self) {
        crate::selected_text::done_with(self.session);
    }

    fn spawn_paste(&self, run: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("paste".into())
            .spawn(run)
            .map(|_| ())
    }

    /// Finishes the transcription pipeline, including immediate model
    /// unloading on early exits.
    fn finished(&self) {
        // DanyWhere: the dictation's own profile ends with it, before the
        // coordinator may start the next one.
        self.app
            .state::<crate::app_profiles::CurrentDictation>()
            .end();
        // DanyWhere: a field that still waits (cancelled, nothing recorded)
        // hears that nothing came, so its button doesn't stay on.
        super::dictation_state(&self.app)
            .field()
            .end_unanswered(&AppSide::of(&self.app));
        self.tm.maybe_unload_immediately("transcription session");
        if let Some(c) = self.app.try_state::<TranscriptionCoordinator>() {
            c.notify_processing_finished();
        }
        // The pipeline just freed its large transient buffers (captured PCM,
        // WAV copy, engine scratch); hand the cached pages back to the OS so
        // they don't sit in malloc arenas until they get swapped out (#1792).
        crate::memory::trim_freed_memory();
    }
}

/// Post-processes a dictation's transcription with `settings`, with earlier
/// dictations from `history` as context when `context` asks for them. The
/// app's post-processing port; it needs no app.
pub(crate) async fn post_process_dictation(
    history: &HistoryManager,
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    context: &ContextQuery,
) -> ProcessedTranscription {
    crate::actions::process_transcription_with_settings(
        settings,
        transcription,
        spoken_instruction,
        post_process,
        &context.misheard,
        |instructions| {
            crate::dictation_context::context_from(
                Some(history as &dyn crate::dictation_context::EarlierDictations),
                settings,
                instructions,
                context,
            )
        },
    )
    .await
}

/// Starts saving a dictation's recording `samples` in `recordings_dir`
/// (History's) and checking it by decoding it, in the background; its file
/// name ([`History::save_recording`]).
pub(crate) fn save_recording_in_background(
    recordings_dir: &Path,
    samples: Vec<f32>,
) -> (String, RecordingSave) {
    let sample_count = samples.len();
    let file_name = crate::audio_toolkit::recording_file_name(&format!(
        "handy-{}",
        chrono::Utc::now().timestamp()
    ));
    let wav_path = recordings_dir.join(&file_name);
    let saving = crate::runtime::spawn_blocking(move || {
        crate::audio_toolkit::save_recording(&wav_path, &samples)
            .map_err(|e| (false, e))
            .and_then(|()| {
                crate::audio_toolkit::verify_recording(&wav_path, sample_count)
                    .map_err(|e| (true, e))
            })
    });
    (file_name, saving)
}

/// The entry `entry_id` of `history` ([`History::entry`]); `None` when it is
/// gone or can't be read.
pub(crate) fn entry_in(history: &HistoryManager, entry_id: i64) -> Option<HistoryEntry> {
    crate::runtime::block_on(history.get_entry_by_id(entry_id))
        .ok()
        .flatten()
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
) -> bool {
    let streaming = app
        .state::<Arc<crate::managers::transcription::TranscriptionManager>>()
        .is_streaming();
    let ports = AppPorts::for_recording(app, settings.clone());
    let values = ProfileValues::from_settings(&settings);
    let session = crate::actions::current_recording_session(app);
    let sends_context = instruction::sends_context_at_the_cut(&values, instruction_key_id);
    let cut = instruction::begin(
        &ports,
        super::dictation_state(app).instruction(),
        Cut {
            session,
            binding_id,
            key_id: instruction_key_id,
            use_streaming_overlay: crate::dictation_snapshot::should_use_streaming_overlay(
                settings.overlay_style,
                streaming,
            ),
            settings,
            sends_context,
        },
    );
    // DanyWhere: a copy with ⌘C put off at the start comes now, while the
    // same application is in front; only when the selection goes along.
    if cut && sends_context {
        crate::selected_text::cut_came(session);
    }
    cut
}

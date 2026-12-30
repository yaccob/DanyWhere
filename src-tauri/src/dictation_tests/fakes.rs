//! DanyWhere: fakes of the ports, for running a dictation in a test.
//!
//! [`FakePorts`] plays the app as a [`Script`] says: what the microphone
//! took, what the speech model heard, what the application in front does
//! with a paste. History is the real one, in a folder of its own, and
//! post-processing is the real one too (against a local server when a test
//! sets one up). Every effect goes into one ordered list of [`Event`]s, so
//! a test checks what the user sees and hears, and in which order.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::app_ports::dictation_flow::post_process_dictation;
use danywhere_audio::audio_toolkit::WordListMatch;
use danywhere_core::append_text::AppendKey;
use danywhere_core::delivery::DictationEnd;
use danywhere_core::dictation_context::{
    CapturedApp, ContextQuery, EntryContextOutcome, FrontCapture, NoApp, WordReplacement,
};
use danywhere_core::dictation_flow::in_progress::{DictationInProgress, DictationNote};
use danywhere_core::dictation_flow::ports::{
    CheckWordList, Deliver, History, InProgress, Overlay, PostProcess, Recording, RecordingFault,
    Report, Session, Transcribe,
};
use danywhere_core::dictation_flow::{RecordingSave, TranscriptionOutcome};
use danywhere_core::dictation_key_inserts::ClipboardReason;
use danywhere_core::events::{CoreEvent, EventSink, HistoryChange};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::insertion::testing::{inserted, FakeInputMethod, ImCall};
use danywhere_core::insertion::PasteOutcome;
use danywhere_core::insertion::{InputMethod, InsertFailure, Inserted};
use danywhere_core::language_decision::LanguageDecision;
use danywhere_core::notices::Notice;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::typed_keys::{HeldEvents, TypedKeys};
use danywhere_core::profile_redo::on_its_way::OnItsWay;
use danywhere_core::profile_redo::{ForInsert, MadeWith, Working};
use danywhere_core::profiles::ProfileValues;
use danywhere_core::settings::{AppSettings, RecordingStorageLimit};
use danywhere_core::transcription_coordinator::{FlowStep, TranscriptionCoordinator};
use danywhere_core::transcription_result::Transcription;
use danywhere_storage::dictation_history::{entry_in, save_recording_with_note};
use danywhere_storage::history::HistoryManager;
use danywhere_storage::save_queue::BesideTheText;

/// The number of samples a scripted recording has: one second.
pub const SAMPLES: usize = 16_000;

/// A second of a quiet tone.
pub fn samples() -> Vec<f32> {
    (0..SAMPLES)
        .map(|i| (i as f32 * 0.05).sin() * 0.2)
        .collect()
}

/// The speech model a scripted transcription names.
pub const MODEL: &str = "fake-model";

/// Where a scripted cancel (Escape) comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelAt {
    /// While the recording is stopped.
    Recording,
    /// While it is transcribed.
    Transcribing,
    /// While its window is waited for.
    Window,
    /// While its word list check runs, which then never finishes.
    WordListCheck,
    /// While it is post-processed, which then never finishes.
    PostProcessing,
    /// Right after post-processing finished.
    AfterPostProcessing,
    /// While the user's hook runs, which then never finishes.
    Hook,
    /// When the paste thread starts.
    PasteThread,
    /// While the text is pasted, which goes on.
    Pasting,
}

/// What the app does in a test dictation.
#[derive(Clone)]
pub struct Script {
    /// DanyWhere: "Insert" while a language model's answer is waited for.
    pub insert: InsertSide,
    /// Something typed during the dictation waits (`typed_keys`).
    pub typed_waits: bool,
    /// What stopping the recording gives.
    pub recording: Option<Recording>,
    /// The recording is written, but reading it back gives something else
    /// (`recording::verify_recording`): History keeps no entry of it.
    pub recording_check_fails: bool,
    /// DanyWhere: how that recording failed before the user ended it
    /// (`Transcribe::recording_fault`); `None`: it ended as asked.
    pub recording_fault: Option<RecordingFault>,
    /// The transcript, or the error transcribing gives.
    pub transcription: Result<String, String>,
    /// DanyWhere: transcribing fails because the model has no files here
    /// and the server didn't take the recording
    /// (`server_dictation::ServerNeededForModel`); the link and the sign-in
    /// say then that it is for this reason. Overrides `transcription`.
    pub needs_server: Option<danywhere_core::server_dictation::ServerNeeded>,
    /// DanyWhere: the language the speech recognition names for it.
    pub language: Option<LanguageDecision>,
    /// What the word list replaced in the transcript.
    pub word_replacements: Vec<WordReplacement>,
    /// The speech model took the word lists as vocabulary.
    pub takes_vocabulary: bool,
    /// DanyWhere: what the transcription says a DanyWhere server had to do
    /// with the transcript; `None`: no server is set.
    pub server: Option<danywhere_core::history_versions::StepServer>,
    /// What the word list check answers: the heard words of the candidates
    /// it confirms, or its error.
    pub word_list_check: Result<Vec<&'static str>, String>,
    /// DanyWhere: the answers of a made-up provider the word list check
    /// asks instead (`word_list_check::testing::FakeProvider`); `None`:
    /// `word_list_check` answers.
    pub check_answers: Option<Vec<Result<Option<String>, String>>>,
    pub cancel_at: Option<CancelAt>,
    /// No newer dictation has started.
    pub owns_ui: bool,
    /// The window the dictation ends in.
    pub window: Option<CapturedApp>,
    /// DanyWhere: the app the dictation ends in is one the settings exclude
    /// from context, so its capture gives no window and says so
    /// (`FrontCapture::Excluded`).
    pub front_excluded: bool,
    /// "Copy Last Transcript" was pressed during the dictation.
    pub copy_requested: bool,
    /// A service call waits for the text.
    pub call_waiting: bool,
    /// The waiting service call takes the text.
    pub service_takes: bool,
    /// History's instruction field waits for the text.
    pub field_waiting: bool,
    /// The text goes on the clipboard, for this reason.
    pub clipboard_reason: Option<ClipboardReason>,
    /// What pasting gives.
    pub paste: Result<PasteOutcome, danywhere_core::insertion::InsertError>,
    /// The user's hook.
    pub hook: Option<fn(&str) -> String>,
    /// The redo for the application in front, and what it shows meanwhile.
    pub redo: Option<ForInsert>,
    pub redo_shows: Vec<Working>,
    /// The paste thread can't be started.
    pub spawn_fails: bool,
    /// The build offers the "Insert Last Dictation" service, as on macOS.
    pub service_available: bool,
    /// DanyWhere may send key presses: the app sets up Enigo only with
    /// Accessibility. Without it a paste that sends keys fails, as in the
    /// app ("Enigo state not initialized").
    pub input_simulation: bool,
    /// What putting the text on the clipboard gives.
    pub clipboard: Result<(), String>,
    /// The user has added DanyWhere's input source.
    pub input_method_added: bool,
    /// What inserting through the input method gives while it is added.
    pub input_method_insert: Result<Inserted, InsertFailure>,
    /// The application in front, by name, which DanyWhere's input method
    /// can insert into only after it restarts once.
    pub app_to_restart: Option<String>,
    /// DanyWhere: what cutting the recording for a spoken instruction gives
    /// (the text section); `None`: nothing to cut.
    pub split: Option<Recording>,
    /// DanyWhere: how many milliseconds of a section's voice the app's
    /// own sound accounts for (`Transcribe::voice_of_own_sound`), per
    /// sound; a sound not named here gives `None`.
    pub own_sound_voice: Vec<(danywhere_core::sound_type::SoundType, usize)>,
    /// DanyWhere: how often `Transcribe::voice_of_own_sound` was asked.
    pub own_sound_asked: usize,
    /// DanyWhere: where it was asked each time, in order.
    pub own_sound_places: Vec<danywhere_core::dictation_flow::ports::OwnSoundPlace>,
    /// DanyWhere: what a server got of the recording while it ran, which
    /// dropping its live side tells (`Transcribe::drop_live`).
    pub sent_ahead: Option<danywhere_core::history_versions::StepServer>,
    /// DanyWhere: how long the app's own sounds play
    /// (`Transcribe::own_sound_ms`): the marimba's half a second.
    pub own_sound_ms: Option<usize>,
    /// DanyWhere: the start sound as the recording noted it at the cut
    /// (`Transcribe::start_sound`).
    pub start_sound: danywhere_core::dictation_flow::after_start_sound::StartSound,
    /// The language the text section was transcribed in.
    pub text_language: Option<LanguageDecision>,
    /// Holds the text section's transcription until opened.
    pub hold_text_section: Option<Gate>,
    /// DanyWhere: holds a dictation's transcription until opened.
    pub hold_transcription: Option<Gate>,
    /// The spoken instruction as heard, or the error transcribing it gives.
    pub instruction: Result<String, String>,
    /// The language the instruction was transcribed in.
    pub instruction_language: Option<LanguageDecision>,
    /// DanyWhere: saving the recording fails with this error once it is
    /// written (a full disk, say), so it isn't saved and checked (review of
    /// 2026-12-05, finding 24).
    pub recording_save_fails: Option<&'static str>,
    /// DanyWhere: saving the History entry fails with this error.
    pub entry_save_fails: Option<&'static str>,
    /// DanyWhere: holds the end of the recording's save until a test opens
    /// it, so a cancel comes while the recording is still being saved.
    pub hold_recording_save: Option<Gate>,
    /// DanyWhere: History's row of the dictation comes only once its
    /// recording is written, as on a busy machine whose scheduler leaves
    /// the flow's thread waiting right after it started the save.
    pub row_after_save: bool,
    /// DanyWhere: the name of the application in front when the text goes
    /// (`Deliver::app_in_front`); `None`: the system doesn't say.
    pub app_in_front: Option<String>,
    /// DanyWhere: the application in front and whether a text field has
    /// the focus when the text goes in (`Deliver::insertion_place`);
    /// `None`: nothing known.
    pub insertion_place: Option<danywhere_core::insertion_place::InsertionPlace>,
    /// DanyWhere: the DanyWhere server the app holds a session with, for
    /// the post-processing (`post_process_place`); `None`: the app has no
    /// client for one. (`server` above is what a transcription says of a
    /// server; this is the session the post-processing asks.)
    pub server_session: Option<danywhere_core::post_process_place::testing::FakeServer>,
    /// DanyWhere: the post-processing fails with this, without asking
    /// anyone: its result is the transcript as heard and this failure, as
    /// `actions::process_transcription_through` gives back for every
    /// failure. `None`: post-processing runs for real.
    pub post_process_fails: Option<danywhere_core::post_process_failure::PostProcessFailure>,
    /// DanyWhere: holds the paste thread until a test opens it, and the
    /// task doesn't wait for it: the dictation's task ends while its text
    /// still goes in, as in the app.
    pub hold_paste: Option<Gate>,
    /// DanyWhere: the app's own speech recognition, which transcribes in
    /// place of `transcription` and `needs_server` and says why a server
    /// was needed (the way from the sign-in to the first dictation,
    /// `first_dictation_tests`). `None`: the script answers.
    pub speech: Option<Arc<dyn Speech>>,
    /// DanyWhere: hears what is in the samples a run gets, in place of
    /// `transcription`: a recording cut for its text pieces is heard part
    /// by part (`spoken_parts`). `None`: the script answers.
    pub ear: Option<fn(&[f32]) -> String>,
    /// DanyWhere: the server the post-processing asks, as the app hands it
    /// over (`chosen_server::PostProcessServer::port`), in place of
    /// `server_session`.
    pub server_port: Option<Arc<dyn danywhere_core::post_process_place::ServerPostProcess>>,
    /// DanyWhere: the test holds History's database, or may: the fakes
    /// count no entries in it, which would wait for it, and what the flow
    /// hands over for History runs on a thread of its own, one job after
    /// the other, as in the app. `false`: at once, in the flow's order.
    pub history_apart: bool,
}

/// DanyWhere: what a test hands [`Script::speech`]: the app's
/// `Transcribe::transcribe` and `Transcribe::why_server_needed`, as
/// `app_ports::dictation_flow` runs them, over a real transcription
/// manager.
pub trait Speech: Send + Sync {
    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription>;
    fn why_server_needed(&self, model: &str) -> danywhere_core::server_dictation::ServerNeeded;
}

/// DanyWhere: what was known of a dictation at one point of its end: the
/// note beside its recording, the row History's page shows and how many
/// entries History has. The points: `recorded` (its recording's save
/// ended and its row shown), `word list check`, `take window` (its text
/// checked), `post processing` (asked for), `saving` (right before its
/// entry is saved).
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub at: &'static str,
    pub note: Option<DictationNote>,
    pub row: Option<DictationInProgress>,
    pub entries: usize,
}

/// DanyWhere: holds a scripted step until a test opens it. Clones share it.
#[derive(Clone, Default)]
pub struct Gate(Arc<(Mutex<bool>, std::sync::Condvar)>);

impl Gate {
    pub fn open(&self) {
        let (open, opened) = &*self.0;
        *open.lock().unwrap() = true;
        opened.notify_all();
    }

    fn pass(&self) {
        let (open, opened) = &*self.0;
        let mut open = open.lock().unwrap();
        while !*open {
            open = opened.wait(open).unwrap();
        }
    }
}

impl Default for Script {
    /// A second of speech, heard as "hello", pasted into the application in
    /// front; nothing else happens.
    fn default() -> Self {
        Self {
            insert: InsertSide::default(),
            typed_waits: false,
            recording: Some(Recording {
                samples: samples(),
                input_silent: false,
                speech: true,
                timeline: Default::default(),
            }),
            recording_check_fails: false,
            recording_fault: None,
            transcription: Ok("hello".to_string()),
            needs_server: None,
            language: None,
            word_replacements: Vec::new(),
            takes_vocabulary: false,
            server: None,
            word_list_check: Ok(Vec::new()),
            check_answers: None,
            cancel_at: None,
            owns_ui: true,
            window: None,
            front_excluded: false,
            copy_requested: false,
            call_waiting: false,
            service_takes: false,
            field_waiting: false,
            clipboard_reason: None,
            paste: Ok(PasteOutcome::Pasted),
            hook: None,
            redo: None,
            redo_shows: Vec::new(),
            spawn_fails: false,
            service_available: true,
            input_simulation: true,
            clipboard: Ok(()),
            input_method_added: false,
            input_method_insert: inserted(),
            app_to_restart: None,
            split: None,
            own_sound_voice: Vec::new(),
            own_sound_asked: 0,
            own_sound_places: Vec::new(),
            sent_ahead: None,
            own_sound_ms: Some(520),
            start_sound: Default::default(),
            text_language: None,
            hold_text_section: None,
            hold_transcription: None,
            instruction: Ok("translate it into Polish".to_string()),
            instruction_language: None,
            recording_save_fails: None,
            entry_save_fails: None,
            hold_recording_save: None,
            row_after_save: false,
            app_in_front: None,
            insertion_place: None,
            server_session: None,
            post_process_fails: None,
            hold_paste: None,
            speech: None,
            ear: None,
            server_port: None,
            history_apart: false,
        }
    }
}

/// One effect of a dictation, as the user or the app would notice it.
// A test keeps a few dozen; their size doesn't matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    StopRecording,
    /// `Report::not_set_up_told`.
    NotSetUpTold,
    CancelStream,
    Transcribe {
        samples: usize,
        load_end_model: bool,
    },
    /// DanyWhere: the recording was cut for a spoken instruction.
    SplitRecording,
    /// The text section of a cut recording went to transcription.
    TranscribeTextSection {
        samples: usize,
    },
    /// DanyWhere: the parts of a recording cut for its text pieces went to
    /// transcription, each by itself (`Transcribe::transcribe_parts`).
    TranscribeParts {
        samples: Vec<usize>,
        load_end_model: bool,
    },
    /// A spoken instruction went to transcription.
    TranscribeInstruction {
        samples: usize,
        load_end_model: bool,
    },
    /// The dictation is done with the speech model, which may unload now.
    ReleaseModel,
    /// DanyWhere: the flow asked why the server can't take the model
    /// (`server_dictation`).
    WhyServerNeeded(String),
    /// The word list check was asked about these candidates.
    CheckWordList(Vec<WordListMatch>),
    /// DanyWhere: the next post-processing request goes with this spoken
    /// instruction (recorded only when it has one).
    SpokenInstruction(String),
    /// A post-processing request was considered; `with_window`: earlier
    /// dictations from this window may go along.
    PostProcess {
        post_process: bool,
        with_window: bool,
    },
    /// DanyWhere: that request goes with a selection an entry from a build
    /// before kept (`ContextQuery::kept_selection`; recorded only when it
    /// has one): a dictation never sends one.
    SelectionSent,
    /// DanyWhere: that request goes with the dictation's language (recorded
    /// only when it has one).
    DictationLanguage(String),
    /// History told the frontend about a new entry.
    HistoryAdded(i64),
    /// History told the frontend about a changed entry.
    HistoryUpdated(i64),
    Remember {
        entry_id: i64,
        profile_id: String,
        end_id: String,
    },
    Hook(String),
    SpawnPaste,
    RedoLookedAt(i64),
    Paste {
        text: String,
        values: Option<ProfileValues>,
        append_text: String,
    },
    ServiceInserted(String),
    /// History's instruction field got the text, or heard that none came.
    Field(Option<String>),
    /// "Copy Last Transcript", or an app that missed the shortcut, put the
    /// text on the clipboard.
    PutOnClipboard(String),
    /// The text was not pasted and was left on the clipboard instead.
    LeftOnClipboard(String),
    /// A call of DanyWhere's input method.
    InputMethod(ImCall),
    /// Asked for the place the text is about to go into, for the "Append"
    /// value's key presses after it.
    KeyWindow,
    /// The "Append" value's key presses after an insertion through the
    /// input method.
    PressKeys(Vec<AppendKey>),
    /// How much of what was typed waits was asked.
    AskedForTyped,
    LetTypedOut,
    Overlay(Overlay),
    StopSound,
    InstructionSound,
    /// A post-processing model on this computer was asked to load.
    WarmUpPostProcessing,
    SendsContext(bool),
    BeginWindowCapture,
    SoundAfterDictation(DictationEnd),
    Raise(Notice),
    RaiseWithoutOverlay(Notice),
    ClearNotice,
    Complete(TranscriptionOutcome, usize),
    Finished,
}

/// What a flow told the pill's paperclip: the recording session, whether
/// the pieces go along, and what the dictation took at its end.
pub type CollectedTold = (
    u64,
    bool,
    Option<danywhere_core::context_collection::Tallies>,
);

pub struct Fake {
    script: Mutex<Script>,
    /// [`Script::insert`], as the dictation has it.
    insert: InsertSide,
    events: Arc<Mutex<Vec<Event>>>,
    cancelled: AtomicBool,
    /// [`FakePorts::texts_inserted`].
    texts_inserted: AtomicUsize,
    /// [`FakePorts::collected_told`].
    collected_told: Mutex<Vec<CollectedTold>>,
    /// Whether the text pieces went along, each time the pill was told
    /// ([`FakePorts::text_goes_told`]).
    text_goes_told: Mutex<Vec<bool>>,
    /// [`FakePorts::text_told`].
    text_told: Mutex<Vec<(u64, bool)>>,
    /// [`FakePorts::name_check_told`].
    name_check_told: Mutex<Vec<(u64, bool)>>,
    /// [`FakePorts::ways_back`].
    ways_back: Arc<AtomicUsize>,
    /// The turn the steps of a dictation's end run in, as the app's.
    delivery_turn: danywhere_core::end_run::DeliveryTurn,
    /// [`FakePorts::watch_signs`].
    signs: Mutex<Option<SignWatch>>,
    /// [`FakePorts::notes_kept`].
    notes_kept: Mutex<Vec<(DictationNote, usize)>>,
    /// DanyWhere: [`FakePorts::rows`] and [`FakePorts::checkpoints`], and
    /// the recording the dictation saved last.
    rows: Mutex<Vec<(Option<DictationInProgress>, usize)>>,
    /// Told at each row pushed onto `rows`.
    row_told: std::sync::Condvar,
    /// The recordings whose file is written, told through `written_told`.
    written: Mutex<Vec<String>>,
    written_told: std::sync::Condvar,
    checkpoints: Mutex<Vec<Checkpoint>>,
    recording: Mutex<Option<String>>,
    /// [`FakePorts::restart_asks`].
    restart_asks: AtomicUsize,
    /// [`FakePorts::transcribed_with`].
    transcribed_with: Mutex<Vec<String>>,
    /// [`FakePorts::asked_without_app`].
    asked_without_app: Mutex<Vec<Option<NoApp>>>,
    /// [`FakePorts::context_outcomes`].
    context_outcomes: Mutex<Vec<(i64, Option<EntryContextOutcome>)>>,
    /// One message per finished dictation ([`FakePorts::expect_finished`]).
    finished: (
        Mutex<std::sync::mpsc::Sender<()>>,
        Mutex<std::sync::mpsc::Receiver<()>>,
    ),
    /// Recordings a dictation started saving, and those whose save ended
    /// ([`FakePorts::recordings`]).
    saves_started: AtomicUsize,
    saves_ended: AtomicUsize,
    /// The notices raised since the last dictation completed, and every
    /// dictation's that raised more than one: no dictation raises two
    /// notices for one failure, in any test (checked when the ports go).
    raised: Mutex<Vec<Notice>>,
    raised_twice: Mutex<Vec<Vec<Notice>>>,
    history: Arc<HistoryManager>,
    /// [`FakePorts::when_an_entry_is_there`].
    on_added: OnAdded,
    _dir: tempfile::TempDir,
    /// DanyWhere: the collection a dictation's text pieces are given back
    /// to or disabled in ([`FakePorts::with_collection`]); none: they go
    /// nowhere.
    collection: Mutex<Option<Arc<danywhere_core::context_collection::ContextCollection>>>,
    /// DanyWhere: how each dictation with text pieces ended for them.
    pieces_over: Mutex<Vec<danywhere_core::context_collection::Outcome>>,
    /// DanyWhere: each time the place a text goes into was asked
    /// (`Deliver::insertion_place`), how many events were recorded by then.
    places_asked: Mutex<Vec<usize>>,
    /// DanyWhere: the coordinator the flow tells of its end, as the app's
    /// session does ([`FakePorts::tell`]); weak, as its thread owns these
    /// ports.
    coordinator: Mutex<std::sync::Weak<TranscriptionCoordinator>>,
    /// DanyWhere: a paste thread held by `Script::hold_paste`.
    held_paste: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// [`FakePorts::flow_told`].
    flow_told: Mutex<Vec<Told>>,
    /// [`FakePorts::work_steps`].
    work_steps: WorkSteps,
    /// Where each thread of the dictation is ([`whereabouts`]).
    whereabouts: whereabouts::Whereabouts,
}

/// DanyWhere: what the flow told the coordinator of how far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Step(FlowStep),
    Inserting,
    Inserted,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let twice = self
            .raised_twice
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !twice.is_empty() && !std::thread::panicking() {
            panic!("a dictation raised more than one notice: {twice:#?}");
        }
    }
}

/// What a test does when History tells of a new entry
/// ([`FakePorts::when_an_entry_is_there`]).
type OnAdded = Arc<Mutex<Option<Box<dyn FnMut() + Send>>>>;

/// History's events as the test dictation's: an entry added or updated.
struct HistoryEvents(Arc<Mutex<Vec<Event>>>, OnAdded);

impl EventSink for HistoryEvents {
    fn send(&self, event: CoreEvent) {
        if matches!(&event, CoreEvent::History(HistoryChange::Added { .. })) {
            if let Some(on_added) = self.1.lock().unwrap().as_mut() {
                on_added();
            }
        }
        let event = match event {
            CoreEvent::History(HistoryChange::Added { entry }) => Event::HistoryAdded(entry.id),
            CoreEvent::History(HistoryChange::Updated { entry }) => Event::HistoryUpdated(entry.id),
            _ => return,
        };
        self.0.lock().unwrap().push(event);
    }
}

/// The ports of a test dictation.
#[derive(Clone)]
pub struct FakePorts(Arc<Fake>);

// DanyWhere: the overlay's board of signs a dictation's flow tells.
mod insert_now;
mod sign_watch;
mod whereabouts;
pub use insert_now::InsertSide;
pub use sign_watch::SignWatch;
// DanyWhere: the steps of the work a dictation's flow tells.
mod work_steps;
pub use work_steps::WorkSteps;
// DanyWhere: History as a test dictation saves into it.
mod history;

impl FakePorts {
    /// DanyWhere: these ports with `collection`, where a dictation's text
    /// pieces are given back or disabled.
    pub fn with_collection(
        self,
        collection: Arc<danywhere_core::context_collection::ContextCollection>,
    ) -> Self {
        *self
            .0
            .collection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(collection);
        self
    }

    /// DanyWhere: each time the place a text goes into was asked, how many
    /// events had been recorded by then.
    pub fn places_asked(&self) -> Vec<usize> {
        self.0
            .places_asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: how often the app's own sound was looked for in a
    /// section (`Transcribe::voice_of_own_sound`).
    pub fn own_sound_asked(&self) -> usize {
        self.script().own_sound_asked
    }

    /// DanyWhere: where the app's own sound was looked for, in order.
    pub fn own_sound_places(&self) -> Vec<danywhere_core::dictation_flow::ports::OwnSoundPlace> {
        self.script().own_sound_places.clone()
    }

    /// DanyWhere: how each dictation with text pieces ended for them, in
    /// order.
    pub fn pieces_over(&self) -> Vec<danywhere_core::context_collection::Outcome> {
        self.0
            .pieces_over
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: runs `then` each time an entry was just stored, before
    /// anything else is done about it: where an app may end.
    pub fn when_an_entry_is_there(&self, then: impl FnMut() + Send + 'static) {
        *self.0.on_added.lock().unwrap() = Some(Box::new(then));
    }

    pub fn new(script: Script) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let events: Arc<Mutex<Vec<Event>>> = Arc::default();
        let on_added = OnAdded::default();
        // A real History, whose commits don't wait for the disk: a flush
        // takes as long as the machine's disk does, seconds on a busy CI
        // machine, longer than a dictation may take here.
        let history = {
            let events = Arc::clone(&events);
            HistoryManager::open_without_flushes(
                dir.path(),
                Arc::new(HistoryEvents(events, Arc::clone(&on_added))),
                Arc::new(|| RecordingStorageLimit::Unlimited),
            )
            .expect("open history")
        };
        Self(Arc::new(Fake {
            insert: script.insert.clone(),
            script: Mutex::new(script),
            events,
            cancelled: AtomicBool::new(false),
            texts_inserted: AtomicUsize::new(0),
            collected_told: Mutex::new(Vec::new()),
            text_goes_told: Mutex::new(Vec::new()),
            text_told: Mutex::new(Vec::new()),
            name_check_told: Mutex::new(Vec::new()),
            ways_back: Arc::new(AtomicUsize::new(0)),
            delivery_turn: danywhere_core::end_run::DeliveryTurn::default(),
            signs: Mutex::new(None),
            notes_kept: Mutex::new(Vec::new()),
            rows: Mutex::new(Vec::new()),
            row_told: std::sync::Condvar::new(),
            written: Mutex::new(Vec::new()),
            written_told: std::sync::Condvar::new(),
            checkpoints: Mutex::new(Vec::new()),
            recording: Mutex::new(None),
            restart_asks: AtomicUsize::new(0),
            transcribed_with: Mutex::new(Vec::new()),
            asked_without_app: Mutex::new(Vec::new()),
            context_outcomes: Mutex::new(Vec::new()),
            finished: {
                let (tx, rx) = std::sync::mpsc::channel();
                (Mutex::new(tx), Mutex::new(rx))
            },
            saves_started: AtomicUsize::new(0),
            saves_ended: AtomicUsize::new(0),
            raised: Mutex::new(Vec::new()),
            raised_twice: Mutex::new(Vec::new()),
            history: Arc::new(history),
            on_added,
            _dir: dir,
            collection: Mutex::new(None),
            pieces_over: Mutex::new(Vec::new()),
            places_asked: Mutex::new(Vec::new()),
            coordinator: Mutex::new(std::sync::Weak::new()),
            held_paste: Mutex::new(None),
            flow_told: Mutex::new(Vec::new()),
            work_steps: WorkSteps::default(),
            whereabouts: whereabouts::Whereabouts::default(),
        }))
    }

    /// DanyWhere: what the flow told the coordinator so far, in order.
    pub fn flow_told(&self) -> Vec<Told> {
        self.0.flow_told.lock().unwrap().clone()
    }

    /// DanyWhere: the limits of the work's steps the flow told
    /// (`Session::work_step`), in their order.
    pub fn work_steps(&self) -> Vec<std::time::Duration> {
        self.0.work_steps.limits()
    }

    /// DanyWhere: every step told, with the events before it (an index into
    /// [`FakePorts::take_events`] taken once at the end) and its session.
    pub fn steps_told(&self) -> &WorkSteps {
        &self.0.work_steps
    }

    /// DanyWhere: the flow tells `coordinator` of its end from now on, as
    /// the app's session does.
    pub fn tell(&self, coordinator: &Arc<TranscriptionCoordinator>) {
        *self.0.coordinator.lock().unwrap() = Arc::downgrade(coordinator);
    }

    fn coordinator(&self) -> Option<Arc<TranscriptionCoordinator>> {
        self.0.coordinator.lock().unwrap().upgrade()
    }

    /// DanyWhere: waits for the paste thread `Script::hold_paste` held,
    /// once its gate is open.
    pub fn join_paste(&self) {
        if let Some(held) = self.0.held_paste.lock().unwrap().take() {
            held.join().expect("the paste thread panicked");
        }
    }

    /// Each note the dictation kept next to its recording until its entry
    /// is saved after the first, which the recording's save writes
    /// (`History::keep_note`), with how many events were recorded before
    /// it; kept apart from the events, which tests compare as a whole.
    pub fn notes_kept(&self) -> Vec<(DictationNote, usize)> {
        self.0.notes_kept.lock().unwrap().clone()
    }

    /// DanyWhere: each dictation in progress the flow told, `None` where it
    /// told that one ended (`InProgress`), in order.
    pub fn rows(&self) -> Vec<Option<DictationInProgress>> {
        let rows = self.0.rows.lock().unwrap();
        rows.iter().map(|(row, _)| row.clone()).collect()
    }

    /// DanyWhere: how many entries History had each time the flow told
    /// that the row ended, in order.
    pub fn row_ends(&self) -> Vec<usize> {
        let rows = self.0.rows.lock().unwrap();
        rows.iter()
            .filter(|(row, _)| row.is_none())
            .map(|(_, entries)| *entries)
            .collect()
    }

    /// DanyWhere: the row History's page shows now: the last one told,
    /// until it was told to end.
    pub fn row(&self) -> Option<DictationInProgress> {
        self.rows().last().cloned().flatten()
    }

    /// DanyWhere: what was known of the dictation at each point the fakes
    /// look at it ([`Checkpoint`]), in order.
    pub fn checkpoints(&self) -> Vec<Checkpoint> {
        self.0.checkpoints.lock().unwrap().clone()
    }

    /// DanyWhere: what is known of the dictation now, as at a checkpoint
    /// `at`: the note beside its recording, the row, History's entries. The
    /// note without the whole entry, which goes into it once it is made
    /// (`dictation_flow::saving`): `flow/history_held_flow.rs` looks at
    /// that.
    pub fn look(&self, at: &'static str) -> Checkpoint {
        let recording = self.0.recording.lock().unwrap().clone();
        let note = recording.and_then(|name| self.0.history.read_note(&name));
        Checkpoint {
            at,
            note: note.map(|note| DictationNote {
                unsaved: None,
                pieces: Vec::new(),
                text_pieces: None,
                ..note
            }),
            row: self.row(),
            entries: self.entries_there(),
        }
    }

    /// Waits until the flow showed a row of the recording `file_name`,
    /// `timeout` at most: whether it did.
    fn wait_for_row(&self, file_name: &str, timeout: Duration) -> bool {
        let rows = self.0.rows.lock().unwrap();
        let (rows, waited) = self
            .0
            .row_told
            .wait_timeout_while(rows, timeout, |rows| {
                !rows
                    .iter()
                    .filter_map(|(row, _)| row.as_ref())
                    .any(|row| row.file_name == file_name)
            })
            .unwrap();
        drop(rows);
        !waited.timed_out()
    }

    fn checkpoint(&self, at: &'static str) {
        let _visit = self.0.whereabouts.enter("checkpoint");
        let seen = self.look(at);
        self.0.checkpoints.lock().unwrap().push(seen);
    }

    /// What the pill's paperclip was told (`Report::collected_context`), in
    /// order; kept apart from the events, which tests compare as a whole.
    pub fn collected_told(&self) -> Vec<CollectedTold> {
        self.0.collected_told.lock().unwrap().clone()
    }

    /// Whether the pill was told that the text pieces go along, each time.
    pub fn text_goes_told(&self) -> Vec<bool> {
        self.0.text_goes_told.lock().unwrap().clone()
    }

    /// Whether the text is post-processed, as each end or cut told the
    /// overlay's ➤ (`Report::text_decided`), with its session, in order.
    pub fn text_told(&self) -> Vec<(u64, bool)> {
        self.0.text_told.lock().unwrap().clone()
    }

    /// Whether the names' check asks somebody, as the flow told the
    /// overlay's ➤ (`Report::name_check_decided`), with its session, in
    /// order.
    pub fn name_check_told(&self) -> Vec<(u64, bool)> {
        self.0.name_check_told.lock().unwrap().clone()
    }

    /// The overlay's board of signs this dictation's flow tells, and where
    /// the signs at each request are noted ([`SignWatch`]).
    pub fn watch_signs(&self, watch: SignWatch) {
        *self.0.signs.lock().unwrap() = Some(watch);
    }

    fn sign_watch(&self) -> Option<SignWatch> {
        self.0.signs.lock().unwrap().clone()
    }

    /// How often the profile's provider took a post-processing over from
    /// the server (`actions::WayBack`).
    pub fn ways_back(&self) -> usize {
        self.0.ways_back.load(Ordering::SeqCst)
    }

    /// How often a dictation's text was in the application in front
    /// (`after_text_inserted`); kept apart from the events, which tests
    /// compare as a whole.
    pub fn texts_inserted(&self) -> usize {
        self.0.texts_inserted.load(Ordering::SeqCst)
    }

    /// How often the flow asked whether the application in front needs a
    /// restart for the input method (`app_to_restart_for_input_method`);
    /// kept apart from the events, which tests compare as a whole.
    pub fn restart_asks(&self) -> usize {
        self.0.restart_asks.load(Ordering::SeqCst)
    }

    /// The model of the settings each transcription got (the recording,
    /// the text section, the instruction), in order; kept apart from the
    /// events, which tests compare as a whole.
    pub fn transcribed_with(&self) -> Vec<String> {
        self.0.transcribed_with.lock().unwrap().clone()
    }

    /// DanyWhere: for each post-processing the flow asked for, why its
    /// query named no app (`ContextQuery::no_app`), `None` when it named
    /// one, in order; kept apart from the events, which tests compare as a
    /// whole.
    pub fn asked_without_app(&self) -> Vec<Option<NoApp>> {
        self.0.asked_without_app.lock().unwrap().clone()
    }

    /// DanyWhere: what the flow stored as what became of the context, each
    /// with its entry, in order (`History::record_context_outcome`); kept
    /// apart from the events, which tests compare as a whole.
    pub fn context_outcomes(&self) -> Vec<(i64, Option<EntryContextOutcome>)> {
        self.0.context_outcomes.lock().unwrap().clone()
    }

    fn note_settings(&self, settings: &AppSettings) {
        self.0
            .transcribed_with
            .lock()
            .unwrap()
            .push(settings.selected_model.clone());
    }

    /// Everything that happened so far, in order; and forgets it.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.events.lock().unwrap())
    }

    /// History's entries, oldest first.
    pub fn entries(&self) -> Vec<HistoryEntry> {
        let conn = self.0.history.get_connection().expect("connection");
        let mut statement = conn
            .prepare(&format!(
                "SELECT {} FROM transcription_history ORDER BY id",
                HistoryManager::entry_columns()
            ))
            .expect("query");
        statement
            .query_map([], HistoryManager::map_entry_row)
            .expect("rows")
            .map(|row| row.expect("row"))
            .collect()
    }

    /// DanyWhere: a redo at a dictation's end works on the entry as it was
    /// made, so that has to be what History reads back of it: checked in
    /// every test in which the text looks at the application in front.
    fn is_what_history_has(&self, made: HistoryEntry) {
        let read = entry_in(&self.0.history, made.id).expect("the entry in History");
        let made = HistoryEntry {
            // What it gets as it is saved.
            title: read.title.clone(),
            spoken_instruction_file: read.spoken_instruction_file.clone(),
            // What the window shows of its pieces.
            text_parts: read.text_parts.clone(),
            ..made
        };
        assert_eq!(made, read, "the entry made and the entry read back");
    }

    /// How many entries History has; 0 where the test may hold its
    /// database ([`Script::history_apart`]).
    fn entries_there(&self) -> usize {
        if self.script().history_apart {
            0
        } else {
            self.entries().len()
        }
    }

    /// The files in History's recordings folder, by name, once every
    /// recording a dictation started saving is saved: what stays on disk
    /// after the dictation, also where it ended without waiting for its
    /// save.
    pub fn recordings(&self) -> Vec<String> {
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while self.0.saves_ended.load(Ordering::SeqCst)
            < self.0.saves_started.load(Ordering::SeqCst)
            && Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut names: Vec<String> = std::fs::read_dir(self.0.history.recordings_dir())
            .expect("the recordings folder")
            .map(|entry| {
                entry
                    .expect("a file in the recordings folder")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// Waits until a dictation that runs in the background finished, and
    /// fails the test where none did within `timeout`, saying how far it
    /// came: the events so far, what the flow told the coordinator, the
    /// coordinator's phase where it was told, and what the provider's
    /// servers this test started saw. `about` goes first in that message.
    pub fn expect_finished(&self, timeout: std::time::Duration, about: &str) {
        let waited = Instant::now();
        let finished = self
            .0
            .finished
            .1
            .lock()
            .unwrap()
            .recv_timeout(timeout)
            .is_ok();
        if !finished {
            panic!("{}", self.not_finished(about, waited.elapsed()));
        }
    }

    /// [`FakePorts::expect_finished`]'s message.
    fn not_finished(&self, about: &str, waited: std::time::Duration) -> String {
        let events = self.0.events.lock().unwrap().clone();
        let phase = self
            .coordinator()
            .map(|coordinator| format!("{:?}", coordinator.phase()))
            .unwrap_or_else(|| "not told".to_string());
        format!(
            "{about}{}no dictation finished within {waited:?}\n\
             events:\n  {}\n\
             told the coordinator: {:?}\n\
             coordinator's phase: {phase}\n\
             threads:\n  {}\n\
             provider's servers:\n{}",
            if about.is_empty() { "" } else { ": " },
            events
                .iter()
                .map(|event| format!("{event:?}"))
                .collect::<Vec<_>>()
                .join("\n  "),
            self.flow_told(),
            self.0.whereabouts.lines(Instant::now()).join("\n  "),
            danywhere_core::llm_test_server::seen_by_servers_of_this_thread(),
        )
    }

    /// Waits until `event` happened; whether it did within `timeout`.
    pub fn wait_for(&self, event: &Event, timeout: std::time::Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.0.events.lock().unwrap().contains(event) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// DanyWhere: Escape, now: the dictation is cancelled from here on.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.0.insert.cancel();
    }

    /// The next dictation goes as `script` says, with the same History.
    pub fn set_script(&self, script: Script) {
        *self.0.script.lock().unwrap() = script;
        self.0.cancelled.store(false, Ordering::SeqCst);
    }

    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        let _waiting = self.0.whereabouts.enter("the script's lock");
        self.0.script.lock().unwrap()
    }

    fn record(&self, event: Event) {
        let kind = whereabouts::kind_of(&format!("{event:?}"));
        {
            let _waiting = self.0.whereabouts.enter("the events' lock");
            self.0.events.lock().unwrap().push(event);
        }
        self.0.whereabouts.recorded(kind);
    }

    /// Notes `notice` as raised by the dictation under way, and the
    /// dictation as one that raised more than one.
    fn raised_once(&self, notice: &Notice) {
        let mut raised = self.0.raised.lock().unwrap();
        raised.push(notice.clone());
        if raised.len() > 1 {
            self.0.raised_twice.lock().unwrap().push(raised.clone());
        }
    }

    fn cancel_if(&self, at: CancelAt) -> bool {
        let now = self.script().cancel_at == Some(at);
        if now {
            self.0.cancelled.store(true, Ordering::SeqCst);
        }
        now
    }
}

impl Transcribe for FakePorts {
    fn stop_recording(&self, _binding_id: &str) -> Option<Recording> {
        let _visit = self.0.whereabouts.enter("stop_recording");
        self.record(Event::StopRecording);
        self.cancel_if(CancelAt::Recording);
        self.script().recording.clone()
    }

    fn recording_fault(&self) -> Option<RecordingFault> {
        let _visit = self.0.whereabouts.enter("recording_fault");
        self.script().recording_fault
    }

    fn cancel_stream(&self) {
        let _visit = self.0.whereabouts.enter("cancel_stream");
        self.record(Event::CancelStream);
    }

    fn drop_live(&self) -> Option<danywhere_core::history_versions::StepServer> {
        let _visit = self.0.whereabouts.enter("drop_live");
        self.record(Event::CancelStream);
        self.script().sent_ahead.clone()
    }

    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        let _visit = self.0.whereabouts.enter("transcribe");
        self.note_settings(settings);
        self.record(Event::Transcribe {
            samples: samples.len(),
            load_end_model,
        });
        self.cancel_if(CancelAt::Transcribing);
        let gate = self.script().hold_transcription.clone();
        if let Some(gate) = gate {
            gate.pass();
        }
        if let Some(ear) = self.script().ear {
            return Ok(Transcription {
                text: ear(&samples),
                language: None,
                word_replacements: Vec::new(),
                model_id: Some(MODEL.to_string()),
                takes_vocabulary: true,
                server: None,
            });
        }
        // Not under the script's lock: it takes its time.
        let speech = self.script().speech.clone();
        if let Some(speech) = speech {
            return speech.transcribe(samples, settings, load_end_model);
        }
        let script = self.script();
        if script.needs_server.is_some() {
            return Err(anyhow::Error::new(
                danywhere_core::server_dictation::ServerNeededForModel {
                    model: settings.selected_model.clone(),
                },
            ));
        }
        match &script.transcription {
            Ok(text) => Ok(Transcription {
                text: text.clone(),
                language: script.language.clone(),
                word_replacements: script.word_replacements.clone(),
                model_id: Some(MODEL.to_string()),
                takes_vocabulary: script.takes_vocabulary,
                server: script.server.clone(),
            }),
            // DanyWhere: with the server that got the recording, where the
            // script names one (`sent_recording`).
            Err(error) => Err(danywhere_core::sent_recording::RecordingSent::wrap(
                anyhow::anyhow!(error.clone()),
                script.server.clone(),
            )),
        }
    }

    fn transcribe_parts(
        &self,
        parts: Vec<Vec<f32>>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Vec<Transcription>> {
        let _visit = self.0.whereabouts.enter("transcribe_parts");
        self.note_settings(settings);
        self.record(Event::TranscribeParts {
            samples: parts.iter().map(Vec::len).collect(),
            load_end_model,
        });
        self.cancel_if(CancelAt::Transcribing);
        let script = self.script();
        let ear = script.ear.expect("a test that cuts hears with an ear");
        if let Err(error) = &script.transcription {
            return Err(anyhow::anyhow!(error.clone()));
        }
        Ok(parts
            .iter()
            .map(|part| Transcription {
                text: ear(part),
                language: None,
                word_replacements: Vec::new(),
                model_id: Some(MODEL.to_string()),
                takes_vocabulary: true,
                server: None,
            })
            .collect())
    }

    fn split_recording(&self, _binding_id: &str) -> Option<Recording> {
        let _visit = self.0.whereabouts.enter("split_recording");
        self.record(Event::SplitRecording);
        self.script().split.clone()
    }

    fn voice_of_own_sound(
        &self,
        _samples: &[f32],
        sound: danywhere_core::sound_type::SoundType,
        place: danywhere_core::dictation_flow::ports::OwnSoundPlace,
        _settings: &AppSettings,
    ) -> Option<usize> {
        let _visit = self.0.whereabouts.enter("voice_of_own_sound");
        let mut script = self.script();
        script.own_sound_asked += 1;
        script.own_sound_places.push(place);
        script
            .own_sound_voice
            .iter()
            .find(|(played, _)| *played == sound)
            .map(|(_, left)| *left)
    }

    fn start_sound(&self) -> danywhere_core::dictation_flow::after_start_sound::StartSound {
        let _visit = self.0.whereabouts.enter("start_sound");
        self.script().start_sound
    }

    fn own_sound_ms(
        &self,
        _sound: danywhere_core::sound_type::SoundType,
        _settings: &AppSettings,
    ) -> Option<usize> {
        let _visit = self.0.whereabouts.enter("own_sound_ms");
        self.script().own_sound_ms
    }

    /// The script's transcript, once its gate is open.
    fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription> {
        let _visit = self.0.whereabouts.enter("transcribe_text_section");
        self.note_settings(settings);
        self.record(Event::TranscribeTextSection {
            samples: samples.len(),
        });
        let gate = self.script().hold_text_section.clone();
        if let Some(gate) = gate {
            gate.pass();
        }
        let script = self.script();
        match &script.transcription {
            Ok(text) => Ok(Transcription {
                text: text.clone(),
                language: script.text_language.clone(),
                word_replacements: script.word_replacements.clone(),
                model_id: Some(MODEL.to_string()),
                takes_vocabulary: script.takes_vocabulary,
                server: script.server.clone(),
            }),
            Err(error) => Err(anyhow::anyhow!(error.clone())),
        }
    }

    fn transcribe_instruction(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
        load_end_model: bool,
    ) -> anyhow::Result<Transcription> {
        let _visit = self.0.whereabouts.enter("transcribe_instruction");
        self.note_settings(settings);
        self.record(Event::TranscribeInstruction {
            samples: samples.len(),
            load_end_model,
        });
        let script = self.script();
        match &script.instruction {
            Ok(text) => Ok(Transcription {
                text: text.clone(),
                language: script.instruction_language.clone(),
                word_replacements: Vec::new(),
                model_id: Some(MODEL.to_string()),
                takes_vocabulary: script.takes_vocabulary,
                server: None,
            }),
            Err(error) => Err(anyhow::anyhow!(error.clone())),
        }
    }

    fn release_model(&self) {
        let _visit = self.0.whereabouts.enter("release_model");
        self.record(Event::ReleaseModel);
    }

    fn why_server_needed(&self, model: &str) -> danywhere_core::server_dictation::ServerNeeded {
        let _visit = self.0.whereabouts.enter("why_server_needed");
        self.record(Event::WhyServerNeeded(model.to_string()));
        let speech = self.script().speech.clone();
        if let Some(speech) = speech {
            return speech.why_server_needed(model);
        }
        self.script()
            .needs_server
            .unwrap_or(danywhere_core::server_dictation::ServerNeeded::Unknown)
    }
}

impl PostProcess for FakePorts {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        spoken_instruction: Option<&str>,
        post_process: bool,
        context: &ContextQuery,
    ) -> impl std::future::Future<Output = ProcessedTranscription> + Send {
        let _visit = self.0.whereabouts.enter("post_process");
        if let Some(instruction) = spoken_instruction {
            self.record(Event::SpokenInstruction(instruction.to_string()));
        }
        self.record(Event::PostProcess {
            post_process,
            with_window: context.window.is_some(),
        });
        self.checkpoint("post processing");
        if context.kept_selection.is_some() {
            self.record(Event::SelectionSent);
        }
        if let Some(language) = &context.dictation_language {
            self.record(Event::DictationLanguage(language.clone()));
        }
        self.0
            .asked_without_app
            .lock()
            .unwrap()
            .push(context.app.is_none().then_some(context.no_app));
        let pend = self.cancel_if(CancelAt::PostProcessing);
        if post_process {
            if let Some(watch) = self.sign_watch() {
                watch.request("post-processing");
            }
        }
        // DanyWhere: the DanyWhere server the script gives the app.
        let server = self.0.script.lock().unwrap().server_session.clone();
        let port = self.0.script.lock().unwrap().server_port.clone();
        let fails = self.0.script.lock().unwrap().post_process_fails.clone();
        async move {
            let _visit = self.0.whereabouts.enter("post_process's future");
            if pend {
                std::future::pending::<()>().await;
            }
            if let Some(failure) = fails.filter(|_| post_process) {
                self.cancel_if(CancelAt::AfterPostProcessing);
                return insert_now::failed(transcription, failure);
            }
            // As the app asks History, or, without a hold on it, at once.
            let beside_the_text = BesideTheText(Arc::clone(&self.0.history));
            let processed = post_process_dictation(
                port.as_deref().or(server.as_ref().map(|server| {
                    server as &dyn danywhere_core::post_process_place::ServerPostProcess
                })),
                None,
                if self.script().history_apart {
                    &beside_the_text as &dyn crate::actions::HistoryAsked
                } else {
                    self.0.history.as_ref()
                },
                settings,
                transcription,
                spoken_instruction,
                post_process,
                context,
                Some({
                    let ways_back = Arc::clone(&self.0.ways_back);
                    let watch = self.sign_watch();
                    Box::new(move || {
                        ways_back.fetch_add(1, Ordering::SeqCst);
                        // As the app's way back tells it: ➤ names the
                        // provider, whom the request goes to now.
                        if let Some(watch) = &watch {
                            watch.told.fell_back(watch.session, &*watch.board);
                            watch.request("way back");
                        }
                    })
                }),
            )
            .await;
            self.cancel_if(CancelAt::AfterPostProcessing);
            processed
        }
    }
}

impl CheckWordList for FakePorts {
    /// Confirms the candidates whose heard words the script names; or,
    /// where the script gives the provider's answers
    /// (`Script::check_answers`) or the check asks the server, asks a
    /// made-up provider with them and the script's server
    /// (`Script::server_port`, else `Script::server_session`) through
    /// `word_list_check::check_by`.
    fn check_word_list(
        &self,
        settings: &AppSettings,
        asker: &danywhere_core::word_list_check::Asker,
        text: &str,
        candidates: &[WordListMatch],
    ) -> impl std::future::Future<
        Output = Result<Vec<WordListMatch>, danywhere_core::word_list_check::CheckFailed>,
    > + Send {
        let _visit = self.0.whereabouts.enter("check_word_list");
        self.record(Event::CheckWordList(candidates.to_vec()));
        self.checkpoint("word list check");
        if let Some(watch) = self.sign_watch() {
            watch.request("names check");
        }
        let pend = self.cancel_if(CancelAt::WordListCheck) || self.0.insert.check_waits();
        let at_server = matches!(asker, danywhere_core::word_list_check::Asker::Server { .. });
        let provider = self
            .script()
            .check_answers
            .clone()
            .or_else(|| at_server.then(Vec::new))
            .map(danywhere_core::word_list_check::testing::FakeProvider::answering);
        let server = self.check_server();
        // A script's error is one without an answer: it may have reached
        // the provider.
        let answer = self
            .script()
            .word_list_check
            .clone()
            .map(|heard| {
                candidates
                    .iter()
                    .filter(|candidate| heard.contains(&candidate.heard.as_str()))
                    .cloned()
                    .collect()
            })
            .map_err(|e| {
                danywhere_core::word_list_check::CheckFailed::new(
                    e,
                    danywhere_core::failed_request::Reached::Maybe,
                )
            });
        let (settings, asker, text, candidates) = (
            settings.clone(),
            asker.clone(),
            text.to_string(),
            candidates.to_vec(),
        );
        async move {
            if pend {
                std::future::pending::<()>().await;
            }
            match provider {
                Some(provider) => {
                    danywhere_core::word_list_check::check_by(
                        &provider,
                        server.as_deref(),
                        &settings,
                        &asker,
                        &text,
                        &candidates,
                    )
                    .await
                }
                None => answer,
            }
        }
    }

    fn check_server_offer(&self) -> Option<danywhere_core::post_process_place::ServerOffer> {
        let _visit = self.0.whereabouts.enter("check_server_offer");
        self.check_server()?.offer()
    }
}

impl FakePorts {
    /// DanyWhere: the server the word list check asks, as the post-processing
    /// asks it: the script's port, else its session.
    fn check_server(
        &self,
    ) -> Option<Arc<dyn danywhere_core::post_process_place::ServerPostProcess>> {
        let _visit = self.0.whereabouts.enter("check_server");
        let script = self.script();
        script.server_port.clone().or_else(|| {
            script.server_session.clone().map(|session| {
                Arc::new(session) as Arc<dyn danywhere_core::post_process_place::ServerPostProcess>
            })
        })
    }
}

impl FakePorts {
    /// The History the dictation is saved in: a real one, in a folder of
    /// its own.
    pub fn history(&self) -> &HistoryManager {
        &self.0.history
    }
}

impl InProgress for FakePorts {
    fn show_in_progress(&self, dictation: &DictationInProgress) {
        let _visit = self.0.whereabouts.enter("show_in_progress");
        if self.script().row_after_save {
            let written = self.0.written.lock().unwrap();
            let (written, waited) = self
                .0
                .written_told
                .wait_timeout_while(written, Duration::from_secs(10), |written| {
                    !written.contains(&dictation.file_name)
                })
                .unwrap();
            drop(written);
            assert!(!waited.timed_out(), "the recording was written");
        }
        let entries = self.entries_there();
        self.0
            .rows
            .lock()
            .unwrap()
            .push((Some(dictation.clone()), entries));
        self.0.row_told.notify_all();
    }

    /// Ends the row only if it shows that dictation, as the app's board.
    fn end_in_progress(&self, file_name: &str) {
        let _visit = self.0.whereabouts.enter("end_in_progress");
        if self
            .row()
            .is_some_and(|dictation| dictation.file_name == file_name)
        {
            let entries = self.entries_there();
            self.0.rows.lock().unwrap().push((None, entries));
        }
    }
}

impl HeldEvents for FakePorts {
    fn held_events(&self) -> Option<usize> {
        self.record(Event::AskedForTyped);
        Some(self.script().typed_waits.into())
    }
}

impl TypedKeys for FakePorts {
    fn delivery_begins(&self, _session: u64) {}
    fn wait_until_in(&self) {}
    fn delivery_ends(&self, _session: u64) {}
    fn release(&self, _until: Instant) {
        self.record(Event::LetTypedOut);
    }
    fn draining(&self) -> bool {
        false
    }
}

impl Deliver for FakePorts {
    fn insert_service_available(&self) -> bool {
        let _visit = self.0.whereabouts.enter("insert_service_available");
        self.script().service_available
    }

    fn app_in_front(&self) -> Option<String> {
        let _visit = self.0.whereabouts.enter("app_in_front");
        self.script().app_in_front.clone()
    }

    fn copies_instead_of_pasting(&self, _session: u64) -> bool {
        let _visit = self.0.whereabouts.enter("copies_instead_of_pasting");
        self.script().copy_requested
    }

    fn call_waiting(&self) -> bool {
        let _visit = self.0.whereabouts.enter("call_waiting");
        self.script().call_waiting
    }

    fn redo_for_app_in_front(
        &self,
        dictation: &OnItsWay,
        show: &dyn Fn(Working),
    ) -> Option<ForInsert> {
        let _visit = self.0.whereabouts.enter("redo_for_app_in_front");
        let entry = dictation.entry();
        self.record(Event::RedoLookedAt(entry.id));
        if !self.script().history_apart {
            self.is_what_history_has(entry);
        }
        let shows = self.script().redo_shows.clone();
        for working in shows {
            show(working);
        }
        self.0.insert.redo();
        self.script().redo.clone()
    }

    fn apply_hook(&self, text: String) -> impl std::future::Future<Output = String> + Send {
        let _visit = self.0.whereabouts.enter("apply_hook");
        self.record(Event::Hook(text.clone()));
        let pend = self.cancel_if(CancelAt::Hook);
        let hook = self.script().hook;
        async move {
            if pend {
                std::future::pending::<()>().await;
            }
            match hook {
                Some(hook) => hook(&text),
                None => text,
            }
        }
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, danywhere_core::insertion::InsertError> {
        let _visit = self.0.whereabouts.enter("paste");
        let sends_keys = values
            .as_ref()
            .is_some_and(|values| danywhere_core::insertion::sends_keys(values.paste_method));
        self.record(Event::Paste {
            text,
            values,
            append_text: append_text.to_string(),
        });
        self.cancel_if(CancelAt::Pasting);
        let script = self.script();
        if sends_keys && !script.input_simulation {
            return Err("Enigo state not initialized".into());
        }
        script.paste.clone()
    }

    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        let _visit = self.0.whereabouts.enter("leave_on_clipboard");
        self.record(Event::LeftOnClipboard(text.to_string()));
        self.script().clipboard.clone()
    }

    fn text_pieces_over(
        &self,
        used: &danywhere_core::context_collection::listing::PiecesUsed<'_>,
        outcome: danywhere_core::context_collection::Outcome,
    ) {
        let _visit = self.0.whereabouts.enter("text_pieces_over");
        // How the text pieces' dictation ended: a dictation that took
        // context alone tells it only for its context.
        if !used.text.is_empty() {
            self.0
                .pieces_over
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(outcome);
        }
        let collection = self
            .0
            .collection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(collection) = collection {
            danywhere_core::context_collection::listing::pieces_over(
                &collection,
                used,
                outcome,
                &danywhere_core::events::testing::RecordingSink::default(),
            );
        }
    }

    fn deliver_to_waiting_call(&self, text: &str) -> bool {
        let _visit = self.0.whereabouts.enter("deliver_to_waiting_call");
        if self.script().service_takes {
            self.record(Event::ServiceInserted(text.to_string()));
        }
        self.script().service_takes
    }

    fn field_waiting(&self) -> bool {
        let _visit = self.0.whereabouts.enter("field_waiting");
        self.script().field_waiting
    }

    fn deliver_to_field(&self, text: Option<String>) {
        let _visit = self.0.whereabouts.enter("deliver_to_field");
        self.record(Event::Field(text));
    }

    fn put_on_clipboard_if_requested(&self, _session: u64, text: &str) -> Option<ClipboardReason> {
        let _visit = self.0.whereabouts.enter("put_on_clipboard_if_requested");
        let reason = self.script().clipboard_reason.clone()?;
        self.record(Event::PutOnClipboard(text.to_string()));
        Some(reason)
    }

    /// Added and inserting as the script says now; its calls go into the
    /// dictation's events.
    fn input_method(&self) -> Arc<dyn InputMethod> {
        let _visit = self.0.whereabouts.enter("input_method");
        let (added, insert) = {
            let script = self.script();
            (
                script.input_method_added,
                script.input_method_insert.clone(),
            )
        };
        let events = Arc::clone(&self.0.events);
        Arc::new(FakeInputMethod::new(added, insert, move |call| {
            events.lock().unwrap().push(Event::InputMethod(call));
        }))
    }

    fn insertion_place(&self) -> danywhere_core::insertion_place::InsertionPlace {
        let _visit = self.0.whereabouts.enter("insertion_place");
        let recorded = self
            .0
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        self.0
            .places_asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(recorded);
        self.script()
            .insertion_place
            .clone()
            .unwrap_or_else(danywhere_core::insertion_place::InsertionPlace::not_known)
    }

    fn delivery_turn(&self) -> Option<&danywhere_core::end_run::DeliveryTurn> {
        let _visit = self.0.whereabouts.enter("delivery_turn");
        Some(&self.0.delivery_turn)
    }

    fn key_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
        let _visit = self.0.whereabouts.enter("key_window");
        self.record(Event::KeyWindow);
        Some(danywhere_core::own_keys::FrontWindow::named(
            "the application in front",
        ))
    }

    fn typed_keys(&self) -> Option<Arc<dyn TypedKeys>> {
        Some(Arc::new(self.clone()))
    }

    /// Fails as a paste that sends keys does without Accessibility.
    fn press_keys(
        &self,
        keys: Vec<AppendKey>,
        window: Option<danywhere_core::own_keys::FrontWindow>,
    ) -> Result<(), String> {
        let _visit = self.0.whereabouts.enter("press_keys");
        assert!(window.is_some(), "the keys get the place");
        self.record(Event::PressKeys(keys));
        if self.script().input_simulation {
            Ok(())
        } else {
            Err("Enigo state not initialized".to_string())
        }
    }

    fn app_to_restart_for_input_method(&self) -> Option<String> {
        let _visit = self.0.whereabouts.enter("app_to_restart_for_input_method");
        self.0.restart_asks.fetch_add(1, Ordering::SeqCst);
        self.script().app_to_restart.clone()
    }
}

impl Report for FakePorts {
    fn overlay(&self, overlay: Overlay) {
        let _visit = self.0.whereabouts.enter("overlay");
        self.record(Event::Overlay(overlay));
    }

    fn stop_sound(&self) {
        let _visit = self.0.whereabouts.enter("stop_sound");
        self.record(Event::StopSound);
    }

    fn instruction_sound(&self) {
        let _visit = self.0.whereabouts.enter("instruction_sound");
        self.record(Event::InstructionSound);
    }

    fn sends_context(&self, sends: bool) {
        let _visit = self.0.whereabouts.enter("sends_context");
        self.record(Event::SendsContext(sends));
    }

    fn collected_context(
        &self,
        session: u64,
        goes: danywhere_core::collected_pill::Goes,
        taken: Option<danywhere_core::context_collection::Tallies>,
    ) {
        let _visit = self.0.whereabouts.enter("collected_context");
        self.0.text_goes_told.lock().unwrap().push(goes.text);
        self.0
            .collected_told
            .lock()
            .unwrap()
            .push((session, goes.context, taken));
    }

    fn text_decided(&self, session: u64, post_process: bool) {
        let _visit = self.0.whereabouts.enter("text_decided");
        self.0
            .text_told
            .lock()
            .unwrap()
            .push((session, post_process));
        if let Some(watch) = self.sign_watch() {
            watch.told.decide_text(session, post_process, &*watch.board);
        }
    }

    fn name_check_decided(
        &self,
        session: u64,
        asks: bool,
        written: Option<&danywhere_core::history_versions::StepServer>,
    ) {
        let _visit = self.0.whereabouts.enter("name_check_decided");
        self.0.name_check_told.lock().unwrap().push((session, asks));
        if let Some(watch) = self.sign_watch() {
            watch
                .told
                .decide_name_check(session, asks, written, &*watch.board);
            if let Some(then) = watch.after_transcript.lock().unwrap().take() {
                then();
            }
        }
    }

    fn sign_held(&self, session: u64) {
        let _visit = self.0.whereabouts.enter("sign_held");
        if let Some(watch) = self.sign_watch() {
            watch.told.hold(session);
        }
    }

    fn sign_let_go(&self, session: u64) {
        let _visit = self.0.whereabouts.enter("sign_let_go");
        if let Some(watch) = self.sign_watch() {
            watch.told.release(session, &*watch.board);
        }
    }

    fn sound_after_dictation(&self, end: DictationEnd) {
        let _visit = self.0.whereabouts.enter("sound_after_dictation");
        self.record(Event::SoundAfterDictation(end));
    }

    fn after_text_inserted(&self) {
        let _visit = self.0.whereabouts.enter("after_text_inserted");
        self.0.texts_inserted.fetch_add(1, Ordering::SeqCst);
    }

    fn not_set_up_told(&self) {
        let _visit = self.0.whereabouts.enter("not_set_up_told");
        self.record(Event::NotSetUpTold);
    }

    fn raise(&self, notice: Notice) {
        let _visit = self.0.whereabouts.enter("raise");
        self.raised_once(&notice);
        self.record(Event::Raise(notice));
    }

    fn raise_without_overlay(&self, notice: Notice) {
        let _visit = self.0.whereabouts.enter("raise_without_overlay");
        self.raised_once(&notice);
        self.record(Event::RaiseWithoutOverlay(notice));
    }

    fn clear_notice(&self) {
        let _visit = self.0.whereabouts.enter("clear_notice");
        self.record(Event::ClearNotice);
    }

    fn complete(&self, outcome: TranscriptionOutcome, sample_count: usize, _stop_time: Instant) {
        let _visit = self.0.whereabouts.enter("complete");
        self.0.raised.lock().unwrap().clear();
        self.record(Event::Complete(outcome, sample_count));
    }
}

impl Session for FakePorts {
    fn work_step(&self, session: u64, limit: std::time::Duration) {
        let _visit = self.0.whereabouts.enter("work_step");
        let before = self.0.events.lock().unwrap().len();
        self.0.work_steps.push(limit, before, session);
    }

    fn cancelled(&self) -> bool {
        let _visit = self.0.whereabouts.enter("cancelled");
        self.0.cancelled.load(Ordering::SeqCst)
    }

    fn owns_ui(&self) -> bool {
        let _visit = self.0.whereabouts.enter("owns_ui");
        self.script().owns_ui
    }

    fn begin_window_capture(&self, _settings: &AppSettings) {
        let _visit = self.0.whereabouts.enter("begin_window_capture");
        self.record(Event::BeginWindowCapture);
    }

    /// The script's window; that the app is excluded when the script says
    /// so; else nothing.
    fn take_window(&self) -> FrontCapture {
        let _visit = self.0.whereabouts.enter("take_window");
        self.checkpoint("take window");
        self.cancel_if(CancelAt::Window);
        let script = self.script();
        if script.front_excluded {
            FrontCapture::Excluded
        } else {
            script.window.clone().into()
        }
    }

    /// Runs `run` on a thread of its own and waits for it, so the paste's
    /// effects come in a fixed order before the task's last ones.
    fn spawn_paste(&self, run: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        let _visit = self.0.whereabouts.enter("spawn_paste");
        self.record(Event::SpawnPaste);
        if self.script().spawn_fails {
            return Err(std::io::Error::other("no thread for the test"));
        }
        self.cancel_if(CancelAt::PasteThread);
        if let Some(gate) = self.script().hold_paste.clone() {
            let held = std::thread::spawn(move || {
                gate.pass();
                run();
            });
            *self.0.held_paste.lock().unwrap() = Some(held);
            return Ok(());
        }
        std::thread::Builder::new()
            .name("paste".into())
            .spawn(run)?
            .join()
            .map_err(|_| std::io::Error::other("the paste thread panicked"))
    }

    fn insert_waiting(&self) -> Arc<danywhere_core::insert_now::Waiting> {
        self.0.insert.waiting()
    }

    /// DanyWhere: told to the coordinator, if any ([`FakePorts::tell`]),
    /// and kept ([`FakePorts::flow_told`]); not an event of the list.
    fn step(&self, step: FlowStep) {
        let _visit = self.0.whereabouts.enter("step");
        self.0.flow_told.lock().unwrap().push(Told::Step(step));
        if let Some(coordinator) = self.coordinator() {
            coordinator.flow_step(step);
        }
    }

    fn inserting(&self) {
        let _visit = self.0.whereabouts.enter("inserting");
        self.0.flow_told.lock().unwrap().push(Told::Inserting);
        if let Some(coordinator) = self.coordinator() {
            coordinator.inserting();
        }
    }

    fn inserted(&self) {
        let _visit = self.0.whereabouts.enter("inserted");
        self.0.flow_told.lock().unwrap().push(Told::Inserted);
        if let Some(coordinator) = self.coordinator() {
            coordinator.inserted();
        }
    }

    fn finished(&self) {
        let _visit = self.0.whereabouts.enter("finished");
        self.record(Event::Finished);
        self.0.insert.finished();
        if let Some(coordinator) = self.coordinator() {
            coordinator.notify_processing_finished();
        }
        let _ = self.0.finished.0.lock().unwrap().send(());
    }

    fn warm_up_post_processing(&self) {
        let _visit = self.0.whereabouts.enter("warm_up_post_processing");
        self.record(Event::WarmUpPostProcessing);
    }
}

//! DanyWhere: the port through which the core and the adapters tell the
//! frontend what changed.
//!
//! Logic sends a [`CoreEvent`] to an [`EventSink`] and knows nothing of
//! Tauri. The app's sink (`app_events`) puts each event on Tauri's event
//! bus under the name and with the payload the frontend listens for; a test
//! passes a [`testing::RecordingSink`] and looks at what was sent.
//!
//! A sink is synchronous and keeps no buffer: an event has gone out when
//! `send` returns, in the order it was sent, from any thread, with or
//! without an async runtime. Notices rely on it: they are sent under their
//! store's lock, so the last event always matches the store.
//!
//! To add an event:
//! 1. a variant of [`CoreEvent`], with the values it carries (types of the
//!    core, never of an adapter or the app);
//! 2. its bus name and payload in `app_events::wire`;
//! 3. a case in the test of `wire`, with the JSON the frontend reads;
//! 4. for a typed event (one the frontend knows from `bindings.ts`), its
//!    wrapper with `tauri_specta::Event` in `app_events` and an entry in
//!    `collect_events!` in `lib.rs`.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::history_entry::HistoryEntry;
use crate::model_spec::DownloadProgress;
use crate::notices::Notice;

/// Where events go: the app's event bus, or a test's record.
pub trait EventSink: Send + Sync {
    /// Sends `event` now. A failure is the sink's to log; the sender goes on.
    fn send(&self, event: CoreEvent);
}

/// Everything the core and the adapters tell the frontend; the bus name
/// each goes out under is in brackets.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreEvent {
    /// A setting changed (`settings-changed`); `setting` names it. The
    /// frontend loads the settings again.
    SettingsChanged { setting: &'static str },
    /// The speech model's state changed (`model-state-changed`).
    ModelState(ModelState),
    /// The models on offer changed (`models-updated`).
    ModelsUpdated,
    /// A model was deleted (`model-deleted`).
    ModelDeleted { model_id: String },
    /// A download of a model or the language detector made progress or
    /// ended (`model-download-*`, `model-verification-*`).
    Download(DownloadEvent),
    /// The streaming overlay's phase (`stream-phase-event`).
    StreamPhase {
        phase: StreamPhase,
        kind: Option<StreamWorkKind>,
    },
    /// A streaming dictation's live text (`stream-text-event`).
    StreamText {
        committed: String,
        tentative: String,
        /// DanyWhere: its source confirms text while the recording runs
        /// (the preview's model, `live_preview`), so the overlay draws the
        /// tentative part paler. A model that confirms only at the end
        /// sends everything as tentative: paler, its whole text would be.
        confirms_while_recording: bool,
    },
    /// The instruction field's dictation ended (`field-dictation`): its
    /// text as heard, `None` when nothing came.
    FieldDictation { text: Option<String> },
    /// History's entries changed (`history-update-payload`).
    History(HistoryChange),
    /// A background transcription's state (`transcription-job`).
    TranscriptionJob {
        entry_id: i64,
        status: TranscriptionJobStatus,
    },
    /// The active notices changed (`notices-changed`): all of them, newest
    /// first, and the one just raised.
    NoticesChanged {
        notices: Vec<Notice>,
        raised: Option<Notice>,
    },
    /// Secure input's state (`secure-input-changed`). Only macOS has
    /// secure input, so the app sends it only there; the allow keeps this
    /// core module free of `target_os`.
    #[allow(dead_code)]
    SecureInput(SecureInputStatus),
    /// A sign-in for post-processing ended
    /// (`post-process-sign-in-finished`).
    SignInFinished(SignInFinished),
    /// The settings window is to show one of its pages
    /// (`show-settings-page`): what a click on the tray's "Open History",
    /// "Settings…" or the line about the DanyWhere server asks for, and
    /// what an entry of macOS's menu bar does (`menu_bar`).
    ShowSettingsPage(SettingsPage),
    /// The collected pieces changed (`collected-context-changed`): how
    /// many pieces each collection, text and context, holds now, with how
    /// many characters, and never a text (`context_collection::listing`).
    CollectedContextChanged(crate::context_collection::listing::CollectionTallies),
}

/// A page of the settings window that something outside the window asks it
/// to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SettingsPage {
    /// History.
    History,
    /// The settings, at their first page.
    Settings,
    /// Application settings › Server (`speech_server`).
    Server,
    /// History with the cursor in its search field.
    HistorySearch,
    /// The user manual.
    Manual,
    /// About.
    About,
    /// About with "Report a Problem" open.
    ReportProblem,
}

/// A change of the speech model's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelState {
    pub kind: ModelStateKind,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub error: Option<String>,
}

/// What happened to the speech model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelStateKind {
    LoadingStarted,
    LoadingCompleted,
    LoadingFailed,
    Unloaded,
    /// Another model was chosen, and it isn't loaded now (it loads on its
    /// next use).
    SelectionChanged,
}

/// A step of a model's download. Every download reports under its id: a
/// model's, the language detector's or the local post-processing model's.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadEvent {
    Progress(DownloadProgress),
    VerificationStarted { model_id: String },
    VerificationCompleted { model_id: String },
    Complete { model_id: String },
    Cancelled { model_id: String },
    Failed { model_id: String, error: String },
}

/// A change of History's entries. An entry is boxed: it is far larger than
/// any other event's values, and every event would take its size.
#[derive(Clone, Debug, PartialEq)]
pub enum HistoryChange {
    Added { entry: Box<HistoryEntry> },
    Updated { entry: Box<HistoryEntry> },
    Deleted { id: i64 },
    Toggled { id: i64 },
}

/// How a sign-in for post-processing ended; `error` says why it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInFinished {
    pub provider: SignInProvider,
    pub ok: bool,
    pub error: Option<SignInFailure>,
    /// OpenRouter after a sign-in: whether the account is on the free tier.
    pub free_tier: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TranscriptionJobStatus {
    /// Waiting behind another job.
    Queued,
    /// `percent` of the audio is transcribed.
    Running {
        percent: u8,
    },
    /// The transcript is being post-processed.
    PostProcessing,
    /// The entry has its new text, or the job was cancelled.
    Finished,
    /// DanyWhere: a post-processing from History came back with the text
    /// the top version already has, so the entry has no new version
    /// (`history_versions::apply_post_processing`); History says so.
    Unchanged,
    Failed {
        error: String,
    },
}

/// Phase of the streaming overlay card, emitted to drive its UI state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum StreamPhase {
    /// Receiving audio / live text (or waiting for the stream to begin). Rust
    /// does not emit this today; the frontend starts in this phase and Rust only
    /// emits transitions away from it.
    Listening,
    /// Finalizing or post-processing — show a spinner.
    Working,
}

/// Semantic kind of "working" phase, used to localize the spinner label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum StreamWorkKind {
    Transcribing,
    Polishing,
}

/// Why a sign-in failed, as [`PostProcessSignInFinished`] tells the
/// frontend: a code, never the error's text (review of 2026-11-27, N5; the
/// error itself goes to the log, without the account's id or a key).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum SignInFailure {
    /// The user cancelled.
    Cancelled,
    /// No callback came within [`SIGN_IN_TIMEOUT`].
    TimedOut,
    /// The user refused in the browser (`error=` in the callback; for
    /// ChatGPT `access_denied`: plan usage not allowed).
    Denied,
    /// ChatGPT signed in but did not grant plan usage.
    NotEligible,
    /// OpenRouter lists no free model DanyWhere can use (none that takes
    /// structured outputs), and the way needs one (N17).
    NoFreeModel,
    /// The provider could not be reached: no connection, or no answer in
    /// time.
    Unreachable,
    /// The provider refused the exchange (an error answer).
    Refused,
    /// Anything else: an answer that can't be trusted, the listener, the
    /// sign-in could not be stored.
    Failed,
}

/// The provider a sign-in is for.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "lowercase")]
pub enum SignInProvider {
    Openrouter,
    Chatgpt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SecureInputStatus {
    /// Secure input is currently enabled (live check)
    pub enabled: bool,
    /// Enabled continuously long enough to be considered stuck (not just a
    /// password field gaining momentary focus)
    pub sustained: bool,
    pub culprit_pid: Option<i32>,
    pub culprit_name: Option<String>,
    /// Carbon fallback registrations are currently active
    pub fallback_active: bool,
    /// Binding ids shadow-registered with identical semantics
    pub covered_bindings: Vec<String>,
    /// Side-specific binding ids widened to match either side while shadowed
    pub degraded_bindings: Vec<String>,
    /// Binding ids that cannot fire at all (e.g. fn+key, registration failure)
    pub uncovered_bindings: Vec<String>,
    /// The user tried to record a shortcut while secure input was active.
    /// Treated as user impact even when every binding is covered, so the
    /// warning banner appears and explains why recording refused.
    pub recorder_blocked: bool,
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{CoreEvent, EventSink};
    use std::sync::{Mutex, PoisonError};

    /// A sink that keeps every event, in the order they came.
    #[derive(Default)]
    pub struct RecordingSink(Mutex<Vec<CoreEvent>>);

    impl RecordingSink {
        /// What was sent since the last call.
        pub fn take(&self) -> Vec<CoreEvent> {
            std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
        }
    }

    impl EventSink for RecordingSink {
        fn send(&self, event: CoreEvent) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::RecordingSink;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_sink_takes_events_from_any_thread_in_their_order() {
        let sink = Arc::new(RecordingSink::default());
        let events: Arc<dyn EventSink> = sink.clone();
        std::thread::spawn(move || {
            events.send(CoreEvent::ModelsUpdated);
            events.send(CoreEvent::SettingsChanged {
                setting: "profiles",
            });
        })
        .join()
        .unwrap();
        assert_eq!(
            sink.take(),
            vec![
                CoreEvent::ModelsUpdated,
                CoreEvent::SettingsChanged {
                    setting: "profiles"
                }
            ]
        );
        assert!(sink.take().is_empty());
    }
}

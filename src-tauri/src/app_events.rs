//! DanyWhere: the app's side of the core's [`EventSink`]. Every
//! [`CoreEvent`] goes onto Tauri's event bus under the name and with the
//! payload the frontend listens for ([`wire`]); the app's own events (the
//! overlay, the theme, updates, the shortcut recorder) are sent where they
//! happen.
//!
//! The typed events (`tauri_specta::Event`, in `bindings.ts`) live here as
//! wrappers: their derive needs Tauri, which the core doesn't know. Each
//! keeps the name, fields and doc comments it had, so `bindings.ts` and the
//! bus names stay as they were; no type of the core may share one of these
//! names, or the TypeScript export refuses both.

use std::sync::Arc;

use log::warn;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use tauri::{AppHandle, Emitter};
use tauri_specta::Event;

use crate::app_ports::AppSide;
use crate::local_llm::LocalModelActivity;
use danywhere_core::dictation_flow::TranscriptionOutcome;
use danywhere_core::events::{
    CoreEvent, DownloadEvent, EventSink, HistoryChange, ModelState, ModelStateKind, SettingsPage,
    SignInFailure, SignInProvider, StreamPhase, StreamWorkKind, TranscriptionJobStatus,
};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::notices::Notice;
use danywhere_core::transcription_coordinator::RecordingPhase;

/// [`EventSink::send`] on the `AppHandle` itself, for code that holds one
/// (decision N11; see [`AppSide`]).
pub trait EventSinkExt {
    /// Sends `event` on the app's event bus now.
    fn send(&self, event: CoreEvent);
}

/// The app's event bus as the core's sink: a failure is logged with the
/// event's name, as most senders did before.
impl EventSink for AppSide {
    fn send(&self, event: CoreEvent) {
        // DanyWhere: the menu bar shows the collected context's number and
        // hears of each change, wherever it was made, as the window does.
        let collected = match &event {
            CoreEvent::CollectedContextChanged(tally) => Some(*tally),
            _ => None,
        };
        let (name, payload) = wire(event);
        if let Err(e) = self.0.emit(name, payload) {
            warn!("Failed to send {name}: {e}");
        }
        if let Some(tally) = collected {
            crate::tray::sync_tray(&self.0);
            // The pill of a dictation that records counts along
            // (`collected_pill`).
            crate::app_ports::dictation_state(&self.0)
                .collected_pill()
                .changed(self, tally.into());
        }
    }
}

impl EventSinkExt for AppHandle {
    fn send(&self, event: CoreEvent) {
        EventSink::send(&AppSide::of(self), event);
    }
}

/// The app's event bus as a sink a manager can keep.
pub fn sink(app: &AppHandle) -> Arc<dyn EventSink> {
    Arc::new(AppSide::of(app))
}

/// `event`'s name on the bus and its payload, as the frontend reads them.
/// A typed event takes its name from its wrapper, so name and type stay
/// together.
pub fn wire(event: CoreEvent) -> (&'static str, Value) {
    match event {
        CoreEvent::SettingsChanged { setting } => {
            ("settings-changed", json!({ "setting": setting }))
        }
        CoreEvent::ModelState(state) => ("model-state-changed", payload(model_state(state))),
        CoreEvent::ModelsUpdated => ("models-updated", Value::Null),
        CoreEvent::ModelDeleted { model_id } => ("model-deleted", Value::String(model_id)),
        CoreEvent::Download(event) => download(event),
        CoreEvent::StreamPhase { phase, kind } => typed(StreamPhaseEvent { phase, kind }),
        CoreEvent::StreamText {
            committed,
            tentative,
            confirms_while_recording,
        } => typed(StreamTextEvent {
            committed,
            tentative,
            confirms_while_recording,
        }),
        CoreEvent::FieldDictation { text } => typed(FieldDictation { text }),
        CoreEvent::History(change) => typed(match change {
            HistoryChange::Added { entry } => HistoryUpdatePayload::Added { entry: *entry },
            HistoryChange::Updated { entry } => HistoryUpdatePayload::Updated { entry: *entry },
            HistoryChange::Deleted { id } => HistoryUpdatePayload::Deleted { id },
            HistoryChange::Toggled { id } => HistoryUpdatePayload::Toggled { id },
        }),
        CoreEvent::TranscriptionJob { entry_id, status } => {
            typed(TranscriptionJob { entry_id, status })
        }
        CoreEvent::NoticesChanged { notices, raised } => typed(NoticesChanged { notices, raised }),
        CoreEvent::SecureInput(status) => ("secure-input-changed", payload(status)),
        CoreEvent::SignInFinished(finished) => typed(PostProcessSignInFinished {
            provider: finished.provider,
            ok: finished.ok,
            error: finished.error,
            free_tier: finished.free_tier,
        }),
        CoreEvent::ShowSettingsPage(page) => typed(ShowSettingsPage { page }),
        CoreEvent::CollectedContextChanged(tally) => typed(CollectedContextChanged {
            pieces: tally.pieces,
            chars: tally.chars,
        }),
    }
}

/// A typed event under its wrapper's name.
fn typed<E: Event + Serialize>(event: E) -> (&'static str, Value) {
    (E::NAME, payload(event))
}

/// `value` as JSON. Every payload here is plain data, so this can't fail;
/// if it did, the event would go out as `null` and say so in the log.
fn payload(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_else(|e| {
        warn!("Cannot serialize an event's payload: {e}");
        Value::Null
    })
}

fn model_state(state: ModelState) -> ModelStateEvent {
    ModelStateEvent {
        event_type: match state.kind {
            ModelStateKind::LoadingStarted => "loading_started",
            ModelStateKind::LoadingCompleted => "loading_completed",
            ModelStateKind::LoadingFailed => "loading_failed",
            ModelStateKind::Unloaded => "unloaded",
            ModelStateKind::SelectionChanged => "selection_changed",
        }
        .to_string(),
        model_id: state.model_id,
        model_name: state.model_name,
        error: state.error,
    }
}

fn download(event: DownloadEvent) -> (&'static str, Value) {
    match event {
        DownloadEvent::Progress(progress) => ("model-download-progress", payload(progress)),
        DownloadEvent::VerificationStarted { model_id } => {
            ("model-verification-started", Value::String(model_id))
        }
        DownloadEvent::VerificationCompleted { model_id } => {
            ("model-verification-completed", Value::String(model_id))
        }
        DownloadEvent::Complete { model_id } => {
            ("model-download-complete", Value::String(model_id))
        }
        DownloadEvent::Cancelled { model_id } => {
            ("model-download-cancelled", Value::String(model_id))
        }
        DownloadEvent::Failed { model_id, error } => (
            "model-download-failed",
            json!({ "model_id": model_id, "error": error }),
        ),
    }
}

/// `model-state-changed`'s payload; the frontend's type of it is written by
/// hand (`lib/types/events.ts`).
#[derive(Clone, Debug, Serialize)]
struct ModelStateEvent {
    pub event_type: String,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub error: Option<String>,
}

/// A background transcription of one History entry.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct TranscriptionJob {
    pub entry_id: i64,
    pub status: TranscriptionJobStatus,
}

/// Live transcription snapshot emitted to the overlay during a streaming run.
/// `committed` is the append-only, flicker-free prefix; `tentative` is the
/// volatile suffix the model may still rewrite.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct StreamTextEvent {
    pub committed: String,
    pub tentative: String,
    /// DanyWhere: the text's source confirms while the recording runs (the
    /// preview's model), so the overlay draws `tentative` paler than
    /// `committed`. `false` for a model that confirms only at the end.
    pub confirms_while_recording: bool,
}

/// Emitted to switch the streaming overlay to a working spinner.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct StreamPhaseEvent {
    pub phase: StreamPhase,
    /// Present only when `phase` is `Working`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<StreamWorkKind>,
}

/// How a sign-in ended; `error` says why it failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct PostProcessSignInFinished {
    pub provider: SignInProvider,
    pub ok: bool,
    pub error: Option<SignInFailure>,
    /// OpenRouter after a sign-in: whether the account is on the free tier.
    pub free_tier: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
#[serde(tag = "action")]
pub enum HistoryUpdatePayload {
    #[serde(rename = "added")]
    Added { entry: HistoryEntry },
    #[serde(rename = "updated")]
    Updated { entry: HistoryEntry },
    #[serde(rename = "deleted")]
    Deleted { id: i64 },
    #[serde(rename = "toggled")]
    Toggled { id: i64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct NoticesChanged {
    /// Every active notice, newest first.
    pub notices: Vec<Notice>,
    /// `None` when a notice was cleared (DanyWhere: or updated in place).
    pub raised: Option<Notice>,
}

/// DanyWhere: the settings window is to show `page`, as a click on the
/// tray's line about the DanyWhere server asks for; the window listens and
/// goes there (`src/stores/navigationRequestStore.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ShowSettingsPage {
    pub page: SettingsPage,
}

/// DanyWhere: where a dictation with the selected model is transcribed now
/// changed (`danywhere_core::dictation_place`); the main window's footer
/// shows it (`src/components/footer/DictationPlace.tsx`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DictationPlaceChanged {
    /// `None` while there is nothing to say.
    pub place: Option<danywhere_core::dictation_place::DictationPlace>,
}

/// What the field hears when its dictation ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct FieldDictation {
    /// The text as heard, trimmed; `None` when nothing came.
    pub text: Option<String>,
}

/// DanyWhere: the dictation between the end of its recording and its
/// History entry changed (`danywhere_core::dictation_flow::in_progress`);
/// History's page shows it as its newest row. Sent after the entry was
/// added, so the page never shows both or neither.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DictationInProgressChanged {
    /// `None`: none is in progress.
    pub dictation: Option<danywhere_core::dictation_flow::in_progress::DictationInProgress>,
}

/// DanyWhere: the overlay's sign that the dictation's audio goes to a server
/// changed (`danywhere_core::server_sign`); only the overlay listens
/// (`src/overlay/ServerSign.tsx`). Sent at each dictation's start and on
/// every change after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ServerSignChanged {
    /// `None`: this computer transcribes, no sign.
    pub sign: Option<danywhere_core::server_sign::ServerSign>,
}

/// DanyWhere: a notice on the overlay is over and gives the running
/// recording's overlay back (`danywhere_core::dictation_state::notice_return`):
/// the overlay shows it as the recording left it, its time, words and signs,
/// a Live panel at work with that work, and resets nothing as for a new
/// recording. Only the overlay listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct OverlayGivenBack {
    /// The Live panel, else the pill.
    pub live: bool,
}

/// DanyWhere: how many keys typed during the dictation in progress wait for
/// its text ("Forward typed keys", `danywhere_core::typed_keys::Forwarding`);
/// the overlay shows the number beside its marks, and nothing at 0. Sent
/// only when the number changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct WaitingKeysChanged {
    pub keys: u32,
}

/// DanyWhere: what the overlay says while another app holds the keys
/// (`danywhere_core::key_lock`); none: nothing any more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct KeyLockHintChanged {
    pub hint: Option<danywhere_core::key_lock::KeyLockHint>,
}

/// DanyWhere: the collected context changed
/// (`danywhere_core::context_collection::listing`): how many pieces it
/// holds now, with how many characters, and never a text. The settings'
/// group asks for the list again
/// (`src/components/settings/collected-context/CollectedContextSettings.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CollectedContextChanged {
    pub pieces: u32,
    pub chars: u32,
}

/// DanyWhere: the collected context in the pill of the dictation in
/// progress (`danywhere_core::collected_pill`): how many pieces, their
/// length and whether they go along; `None`: no pieces, nothing shows.
/// Numbers only. Only the overlay listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DictationPiecesChanged {
    pub shown: Option<danywhere_core::collected_pill::DictationPieces>,
}

/// DanyWhere: what a shortcut of the collected context did
/// (`danywhere_core::context_keys`), for the overlay's notice
/// (`src/overlay/collectedNotice.ts`): an application and lengths, never
/// a text or a window's title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CollectedContextNotice {
    pub notice: danywhere_core::context_keys::CollectedNotice,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct RecordingStateEvent {
    pub phase: RecordingPhase,
}

/// Emitted when a dictation finishes (not on cancel); onboarding uses it to measure speed.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct TranscriptionCompleteEvent {
    pub outcome: TranscriptionOutcome,
    pub audio_seconds: f64,
    pub wait_seconds: f64,
}

/// What the local post-processing model is doing (`local_llm::activity`),
/// sent whenever that or `request_waits` changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct LocalModelActivityChanged {
    /// The model the activity is about (one server runs one model at a
    /// time); `None` while idle. Every other model is idle.
    pub model_id: Option<String>,
    pub activity: LocalModelActivity,
    /// A post-processing request (a dictation's or the settings' sample) is waiting for this load or preparation to end.
    pub request_waits: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::{SecureInputStatus, SignInFinished};
    use danywhere_core::model_spec::DownloadProgress;
    use danywhere_core::notices::{NoticeCode, NoticeSource};

    fn entry(id: i64) -> HistoryEntry {
        HistoryEntry {
            id,
            file_name: "handy-1764180000.opus".to_string(),
            timestamp: 1_764_180_000,
            saved: false,
            title: "Dec 1".to_string(),
            transcription_text: "hello".to_string(),
            post_processed_text: None,
            post_process_prompt: None,
            post_process_requested: false,
            own_post_process_requested: None,
            source_name: None,
            language: None,
            language_source: None,
            transcription_model: None,
            recording_removed: false,
            recording_not_saved: false,
            versions: Vec::new(),
            window_context: Default::default(),
            spoken_instruction: None,
            spoken_instruction_file: None,
            selection: None,
            dictation: None,
            recording_servers: Vec::new(),
        }
    }

    fn state(kind: ModelStateKind, id: Option<&str>, name: Option<&str>, error: Option<&str>) {
        let (bus, payload) = wire(CoreEvent::ModelState(ModelState {
            kind,
            model_id: id.map(str::to_string),
            model_name: name.map(str::to_string),
            error: error.map(str::to_string),
        }));
        assert_eq!(bus, "model-state-changed");
        let event_type = match kind {
            ModelStateKind::LoadingStarted => "loading_started",
            ModelStateKind::LoadingCompleted => "loading_completed",
            ModelStateKind::LoadingFailed => "loading_failed",
            ModelStateKind::Unloaded => "unloaded",
            ModelStateKind::SelectionChanged => "selection_changed",
        };
        assert_eq!(
            payload,
            json!({
                "event_type": event_type,
                "model_id": id,
                "model_name": name,
                "error": error,
            })
        );
    }

    // The bus names are what the frontend listens for; the typed ones come
    // from the wrappers' type names, so a renamed wrapper would move them.
    #[test]
    fn each_wrapper_keeps_its_bus_name() {
        assert_eq!(TranscriptionJob::NAME, "transcription-job");
        assert_eq!(StreamTextEvent::NAME, "stream-text-event");
        assert_eq!(StreamPhaseEvent::NAME, "stream-phase-event");
        assert_eq!(
            PostProcessSignInFinished::NAME,
            "post-process-sign-in-finished"
        );
        assert_eq!(HistoryUpdatePayload::NAME, "history-update-payload");
        assert_eq!(NoticesChanged::NAME, "notices-changed");
        assert_eq!(FieldDictation::NAME, "field-dictation");
        assert_eq!(RecordingStateEvent::NAME, "recording-state-event");
        assert_eq!(
            LocalModelActivityChanged::NAME,
            "local-model-activity-changed"
        );
        assert_eq!(
            TranscriptionCompleteEvent::NAME,
            "transcription-complete-event"
        );
    }

    // The settings and the overlay read the model's state, which model it is
    // about and whether a request waits for it.
    #[test]
    fn the_local_model_s_activity_names_its_state_and_whether_a_request_waits() {
        let event = LocalModelActivityChanged {
            model_id: Some("gemma-4-12b".to_string()),
            activity: LocalModelActivity::Failed {
                reason: "no port".to_string(),
            },
            request_waits: false,
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({
                "model_id": "gemma-4-12b",
                "activity": { "state": "failed", "reason": "no port" },
                "request_waits": false
            })
        );
        let event = LocalModelActivityChanged {
            model_id: Some("gemma-4-12b".to_string()),
            activity: LocalModelActivity::Loading,
            request_waits: true,
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({ "model_id": "gemma-4-12b", "activity": { "state": "loading" }, "request_waits": true })
        );
        let event = LocalModelActivityChanged {
            model_id: None,
            activity: LocalModelActivity::Idle,
            request_waits: false,
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({ "model_id": null, "activity": { "state": "idle" }, "request_waits": false })
        );
    }

    // The frontend reads only `setting` (`stores/settingsStore.ts`).
    #[test]
    fn a_changed_setting_names_only_the_setting() {
        assert_eq!(
            wire(CoreEvent::SettingsChanged {
                setting: "selected_microphone"
            }),
            (
                "settings-changed",
                json!({ "setting": "selected_microphone" })
            )
        );
    }

    #[test]
    fn the_model_state_keeps_every_field_with_its_kind() {
        state(ModelStateKind::LoadingStarted, Some("parakeet"), None, None);
        state(
            ModelStateKind::LoadingCompleted,
            Some("parakeet"),
            Some("Parakeet V3"),
            None,
        );
        state(
            ModelStateKind::LoadingFailed,
            Some("parakeet"),
            None,
            Some("no file"),
        );
        state(ModelStateKind::Unloaded, None, None, None);
        state(
            ModelStateKind::SelectionChanged,
            Some("whisper"),
            Some("Whisper"),
            None,
        );
    }

    #[test]
    fn the_model_list_and_a_deleted_model() {
        assert_eq!(
            wire(CoreEvent::ModelsUpdated),
            ("models-updated", Value::Null)
        );
        assert_eq!(
            wire(CoreEvent::ModelDeleted {
                model_id: "parakeet".to_string()
            }),
            ("model-deleted", json!("parakeet"))
        );
    }

    #[test]
    fn a_download_reports_progress_and_its_steps_under_its_id() {
        let progress = |bytes_per_sec| {
            wire(CoreEvent::Download(DownloadEvent::Progress(
                DownloadProgress {
                    model_id: "parakeet".to_string(),
                    downloaded: 50,
                    total: 200,
                    percentage: 25.0,
                    bytes_per_sec,
                },
            )))
        };
        assert_eq!(
            progress(Some(1000.0)),
            (
                "model-download-progress",
                json!({
                    "model_id": "parakeet",
                    "downloaded": 50,
                    "total": 200,
                    "percentage": 25.0,
                    "bytes_per_sec": 1000.0,
                })
            )
        );
        assert_eq!(progress(None).1["bytes_per_sec"], Value::Null);
        let id = || "local-llm:gemma".to_string();
        for (event, bus) in [
            (
                DownloadEvent::VerificationStarted { model_id: id() },
                "model-verification-started",
            ),
            (
                DownloadEvent::VerificationCompleted { model_id: id() },
                "model-verification-completed",
            ),
            (
                DownloadEvent::Complete { model_id: id() },
                "model-download-complete",
            ),
            (
                DownloadEvent::Cancelled { model_id: id() },
                "model-download-cancelled",
            ),
        ] {
            assert_eq!(
                wire(CoreEvent::Download(event)),
                (bus, json!("local-llm:gemma"))
            );
        }
        assert_eq!(
            wire(CoreEvent::Download(DownloadEvent::Failed {
                model_id: id(),
                error: "no space".to_string()
            })),
            (
                "model-download-failed",
                json!({ "model_id": "local-llm:gemma", "error": "no space" })
            )
        );
    }

    #[test]
    fn the_stream_events_keep_their_shape() {
        assert_eq!(
            wire(CoreEvent::StreamPhase {
                phase: StreamPhase::Working,
                kind: Some(StreamWorkKind::Polishing),
            }),
            (
                "stream-phase-event",
                json!({ "phase": "working", "kind": "polishing" })
            )
        );
        // `kind` is left out without one, not sent as null.
        assert_eq!(
            wire(CoreEvent::StreamPhase {
                phase: StreamPhase::Listening,
                kind: None,
            }),
            ("stream-phase-event", json!({ "phase": "listening" }))
        );
        assert_eq!(
            wire(CoreEvent::StreamText {
                committed: "Hello".to_string(),
                tentative: " wor".to_string(),
                confirms_while_recording: true,
            }),
            (
                "stream-text-event",
                json!({ "committed": "Hello", "tentative": " wor", "confirms_while_recording": true })
            )
        );
    }

    #[test]
    fn the_window_is_asked_for_the_page_server() {
        assert_eq!(
            wire(CoreEvent::ShowSettingsPage(SettingsPage::Server)),
            ("show-settings-page", json!({ "page": "server" }))
        );
    }

    #[test]
    fn the_collected_context_says_its_tally_only() {
        assert_eq!(
            wire(CoreEvent::CollectedContextChanged(
                danywhere_core::context_collection::listing::ContextTally {
                    pieces: 3,
                    chars: 80,
                }
            )),
            (
                "collected-context-changed",
                json!({ "pieces": 3, "chars": 80 })
            )
        );
    }

    #[test]
    fn the_field_hears_its_text_or_nothing() {
        assert_eq!(
            wire(CoreEvent::FieldDictation {
                text: Some("shorter".to_string())
            }),
            ("field-dictation", json!({ "text": "shorter" }))
        );
        assert_eq!(
            wire(CoreEvent::FieldDictation { text: None }),
            ("field-dictation", json!({ "text": null }))
        );
    }

    #[test]
    fn a_history_change_says_its_action() {
        let (bus, added) = wire(CoreEvent::History(HistoryChange::Added {
            entry: Box::new(entry(7)),
        }));
        assert_eq!(bus, "history-update-payload");
        assert_eq!(added["action"], "added");
        assert_eq!(added["entry"]["id"], 7);
        assert_eq!(added["entry"]["transcription_text"], "hello");
        // Fields without a value are left out, as History sends them.
        assert!(added["entry"].get("spoken_instruction").is_none());
        let (_, updated) = wire(CoreEvent::History(HistoryChange::Updated {
            entry: Box::new(entry(8)),
        }));
        assert_eq!(updated["action"], "updated");
        assert_eq!(updated["entry"]["id"], 8);
        assert_eq!(
            wire(CoreEvent::History(HistoryChange::Deleted { id: 9 })).1,
            json!({ "action": "deleted", "id": 9 })
        );
        assert_eq!(
            wire(CoreEvent::History(HistoryChange::Toggled { id: 10 })).1,
            json!({ "action": "toggled", "id": 10 })
        );
    }

    #[test]
    fn a_job_reports_its_state() {
        assert_eq!(
            wire(CoreEvent::TranscriptionJob {
                entry_id: 3,
                status: TranscriptionJobStatus::Running { percent: 40 },
            }),
            (
                "transcription-job",
                json!({ "entry_id": 3, "status": { "state": "running", "percent": 40 } })
            )
        );
        assert_eq!(
            wire(CoreEvent::TranscriptionJob {
                entry_id: 3,
                status: TranscriptionJobStatus::PostProcessing,
            })
            .1,
            json!({ "entry_id": 3, "status": { "state": "post_processing" } })
        );
    }

    #[test]
    fn the_notices_go_with_the_one_raised() {
        let notice = Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation);
        let (bus, payload) = wire(CoreEvent::NoticesChanged {
            notices: vec![notice.clone()],
            raised: Some(notice.clone()),
        });
        assert_eq!(bus, "notices-changed");
        let expected = serde_json::to_value(&notice).unwrap();
        assert_eq!(
            payload,
            json!({ "notices": [expected.clone()], "raised": expected })
        );
        assert_eq!(
            wire(CoreEvent::NoticesChanged {
                notices: Vec::new(),
                raised: None,
            })
            .1,
            json!({ "notices": [], "raised": null })
        );
    }

    #[test]
    fn secure_input_sends_its_whole_status() {
        let status = SecureInputStatus {
            enabled: true,
            sustained: true,
            culprit_pid: Some(42),
            culprit_name: Some("loginwindow".to_string()),
            fallback_active: false,
            covered_bindings: vec!["transcribe".to_string()],
            degraded_bindings: Vec::new(),
            uncovered_bindings: Vec::new(),
            recorder_blocked: false,
        };
        assert_eq!(
            wire(CoreEvent::SecureInput(status)),
            (
                "secure-input-changed",
                json!({
                    "enabled": true,
                    "sustained": true,
                    "culprit_pid": 42,
                    "culprit_name": "loginwindow",
                    "fallback_active": false,
                    "covered_bindings": ["transcribe"],
                    "degraded_bindings": [],
                    "uncovered_bindings": [],
                    "recorder_blocked": false,
                })
            )
        );
    }

    #[test]
    fn a_sign_in_says_how_it_ended() {
        assert_eq!(
            wire(CoreEvent::SignInFinished(SignInFinished {
                provider: SignInProvider::Openrouter,
                ok: false,
                error: Some(SignInFailure::TimedOut),
                free_tier: None,
            })),
            (
                "post-process-sign-in-finished",
                json!({
                    "provider": "openrouter",
                    "ok": false,
                    "error": "timed_out",
                    "free_tier": null,
                })
            )
        );
        assert_eq!(
            wire(CoreEvent::SignInFinished(SignInFinished {
                provider: SignInProvider::Openrouter,
                ok: true,
                error: None,
                free_tier: Some(true),
            }))
            .1,
            json!({"provider": "openrouter", "ok": true, "error": null, "free_tier": true})
        );
    }
}

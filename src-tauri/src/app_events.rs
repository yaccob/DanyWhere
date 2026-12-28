//! DanyWhere: the app's side of the core's [`EventSink`]. Every
//! [`CoreEvent`] goes onto Tauri's event bus as the typed event the
//! frontend listens for ([`deliver`]); the app's own events (the overlay's
//! in [`overlay`], the theme, updates, the shortcut recorder) are sent
//! where they happen.
//!
//! Every event between the backend and the windows is typed
//! (`tauri_specta::Event`, in `bindings.ts`, listed in `collect_events!` in
//! `lib.rs`); `bun run check:layers` fails on one sent or listened to by a
//! name typed by hand (R8). The types live here as wrappers: their derive
//! needs Tauri, which the core doesn't know. A type's name in kebab case is
//! its name on the bus, so each keeps the name it had there; no type of the
//! core may share one of these names, or the TypeScript export refuses both.

pub mod overlay;

use std::sync::Arc;

use log::warn;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_ports::AppSide;
use crate::local_llm::LocalModelActivity;
use danywhere_core::dictation_flow::TranscriptionOutcome;
use danywhere_core::events::{
    CoreEvent, DownloadEvent, EventSink, HistoryChange, ModelState, ModelStateKind,
    SecureInputStatus, SignInFailure, SignInProvider, StreamPhase, StreamWorkKind,
    TranscriptionJobStatus,
};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::model_spec::DownloadProgress;
use danywhere_core::notices::Notice;
use danywhere_core::settings::Theme;
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_core::workflow::{CircleChange, WorkflowCircleNow};

/// [`EventSink::send`] on the `AppHandle` itself, for code that holds one
/// (decision N11; see [`AppSide`]).
pub trait EventSinkExt {
    /// Sends `event` on the app's event bus now.
    fn send(&self, event: CoreEvent);
}

/// Where a typed event goes: Tauri's bus in the app, a list in tests.
pub trait Bus {
    /// Sends `event` under its name ([`Event::NAME`]).
    fn put<E: Event + Serialize + Clone>(&self, event: E);
    /// The label of the one window that says what every window hears of
    /// and the person is to read once (`WindowInFront::telling`
    /// of `danywhere_core::app_windows`). Waits for no window.
    fn telling(&self) -> String;
}

/// Tauri's bus to every window: a failure is logged with the event's name,
/// as most senders did before.
impl Bus for AppHandle {
    fn put<E: Event + Serialize + Clone>(&self, event: E) {
        if let Err(e) = event.emit(self) {
            warn!("Failed to send {}: {e}", E::NAME);
        }
    }

    fn telling(&self) -> String {
        crate::app_ports::windows::telling(self)
    }
}

/// The app's event bus as the core's sink.
impl EventSink for AppSide {
    fn send(&self, event: CoreEvent) {
        // DanyWhere: the menu bar shows the collected context's number and
        // hears of each change, wherever it was made, as the window does.
        let collected = match &event {
            CoreEvent::CollectedContextChanged(tally) => Some(*tally),
            _ => None,
        };
        deliver(event, &self.0);
        if let Some(tally) = collected {
            crate::tray::sync_tray(&self.0);
            // The pill of a dictation that records counts along
            // (`collected_pill`).
            // The text pieces a running dictation took are that one's,
            // so the pill counts the free ones (`free_tallies`).
            // A piece brought back while it records is the next one's
            // (`free_tallies_since`).
            let state = crate::app_ports::dictation_state(&self.0);
            let collection = self
                .0
                .try_state::<Arc<danywhere_core::context_collection::ContextCollection>>();
            let free = collection
                .as_ref()
                .map(|collection| collection.free_tallies_since(state.sessions().began_at_ms()))
                .unwrap_or_else(|| tally.into());
            // What was removed can be brought back for a while only.
            if let Some(collection) = &collection {
                danywhere_core::context_collection::undo::forget_in_time(
                    collection.inner(),
                    sink(&self.0),
                );
            }
            state.collected_pill().changed(self, free);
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

/// Puts `event` on `bus` as the typed event the frontend listens for; each
/// type's name is its name on the bus, so name and type stay together.
pub fn deliver(event: CoreEvent, bus: &impl Bus) {
    match event {
        CoreEvent::ModelState(state) => bus.put(model_state(state)),
        CoreEvent::ModelsUpdated => bus.put(ModelsUpdated),
        CoreEvent::ModelDeleted { model_id } => bus.put(ModelDeleted(model_id)),
        CoreEvent::Download(event) => download(event, bus),
        CoreEvent::StreamPhase { phase, kind } => bus.put(StreamPhaseEvent { phase, kind }),
        CoreEvent::StreamText {
            committed,
            tentative,
            confirms_while_recording,
        } => bus.put(StreamTextEvent {
            committed,
            tentative,
            confirms_while_recording,
        }),
        CoreEvent::FieldDictation { text } => bus.put(FieldDictation { text }),
        CoreEvent::History(change) => bus.put(match change {
            HistoryChange::Added { entry } => HistoryUpdatePayload::Added { entry: *entry },
            HistoryChange::Updated { entry } => HistoryUpdatePayload::Updated { entry: *entry },
            HistoryChange::Deleted { id } => HistoryUpdatePayload::Deleted { id },
            HistoryChange::Toggled { id, saved } => HistoryUpdatePayload::Toggled { id, saved },
        }),
        CoreEvent::TranscriptionJob { entry_id, status } => {
            bus.put(TranscriptionJob { entry_id, status })
        }
        CoreEvent::NoticesChanged { notices, raised } => {
            let tell_in = bus.telling();
            bus.put(NoticesChanged {
                notices,
                raised,
                tell_in,
            })
        }
        CoreEvent::SecureInput(status) => bus.put(SecureInputChanged(status)),
        CoreEvent::SignInFinished(finished) => bus.put(PostProcessSignInFinished {
            provider: finished.provider,
            ok: finished.ok,
            error: finished.error,
            free_tier: finished.free_tier,
        }),
        CoreEvent::CollectedContextChanged(tallies) => bus.put(CollectedContextChanged {
            text: tallies.text,
            context: tallies.context,
        }),
        CoreEvent::KeyLabelsChanged => bus.put(KeyLabelsChanged),
    }
}

fn model_state(state: ModelState) -> ModelStateChanged {
    ModelStateChanged {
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

fn download(event: DownloadEvent, bus: &impl Bus) {
    match event {
        DownloadEvent::Progress(progress) => bus.put(ModelDownloadProgress(progress)),
        DownloadEvent::VerificationStarted { model_id } => {
            bus.put(ModelVerificationStarted(model_id))
        }
        DownloadEvent::VerificationCompleted { model_id } => {
            bus.put(ModelVerificationCompleted(model_id))
        }
        DownloadEvent::Complete { model_id } => bus.put(ModelDownloadComplete(model_id)),
        DownloadEvent::Cancelled { model_id } => bus.put(ModelDownloadCancelled(model_id)),
        DownloadEvent::Failed { model_id, error } => {
            let tell_in = bus.telling();
            bus.put(ModelDownloadFailed {
                model_id,
                error,
                tell_in,
            })
        }
    }
}

/// The stored settings changed; every window reads them again
/// (`stores/settingsStore.ts`). Sent in one place only, after each stored
/// change, whoever made it (`SettingsFile::changed`, the look of
/// `tray::AfterChange` in `lib.rs`): several changes in a row may be told
/// once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct SettingsChanged;

/// The speech model's state changed: a load began, ended or failed, the
/// model was unloaded or another one selected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelStateChanged {
    /// `loading_started`, `loading_completed`, `loading_failed`,
    /// `unloaded` or `selection_changed`.
    pub event_type: String,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub error: Option<String>,
}

/// The list of speech models changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelsUpdated;

/// The model with this id was deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDeleted(pub String);

/// How far a model's download is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDownloadProgress(pub DownloadProgress);

/// The downloaded files of the model with this id are being checked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelVerificationStarted(pub String);

/// The check of the model's downloaded files is over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelVerificationCompleted(pub String);

/// The model with this id is downloaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDownloadComplete(pub String);

/// The download of the model with this id was cancelled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDownloadCancelled(pub String);

/// The download of a model failed, and why. Every window hears of it, since
/// each shows the download's state; the one labelled `tell_in` tells the
/// person, so that the notice comes once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ModelDownloadFailed {
    pub model_id: String,
    pub error: String,
    pub tell_in: String,
}

/// Whether another app holds the keys (macOS Secure Input), and what that
/// means for the shortcuts (`SecureInputWarning.tsx`).
#[derive(Clone, Debug, PartialEq, Serialize, Type, tauri_specta::Event)]
pub struct SecureInputChanged(pub SecureInputStatus);

/// The workflow whose keys apply is in another circle without a recording
/// now, and why (`app_ports::workflow_circle`). A window that opens later
/// asks `get_workflow_circle_now` first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct WorkflowCircleChanged {
    pub now: WorkflowCircleNow,
    pub why: CircleChange,
}

/// DanyWhere: the keyboard's layout changed, and with it what is printed on
/// the keys: every window asks `get_key_labels` anew
/// (`src/lib/followKeyLabels.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct KeyLabelsChanged;

/// The app's theme setting changed; the recording overlay applies it
/// (`src/overlay/main.tsx`), since it can't see the settings window's
/// document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ThemeChanged(pub Theme);

/// The theme file's CSS after it was saved or deleted (`theme_file`),
/// `None` for the built-in styles alone; every window applies it
/// (`src/lib/loadUserTheme.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UserThemeChanged(pub Option<String>);

/// The tray's "Check for Updates": the main window checks now
/// (`UpdateChecker.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CheckForUpdates;

/// DanyWhere was asked to quit (`danywhere_core::quit`): each window, shown
/// or not, saves what is typed in the field with the cursor and then says so
/// with `answer_quit` (`src/lib/fieldSaves.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct QuitAsked;

/// DanyWhere: a new version was announced by itself (the system's
/// notification, or the window in front alone): the window shows its bar
/// (`app_ports::update_announce`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UpdateAnnounced {
    pub version: String,
}

/// DanyWhere: a restart into a package replaced on disk took the settings
/// window off the screen and asks it whether it holds text typed and not
/// saved: the window answers with `answer_unsaved_input` and this number,
/// after whatever it told before (`app_ports::package_replaced`). Before a
/// restart the person asked for the window stays and has the field with the
/// cursor left first (`leave_field`), which saves one that saves as it is
/// left (`src/lib/fieldSaves.ts`), and answers once that is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UnsavedInputAsked {
    pub asked: u32,
    pub leave_field: bool,
}

/// DanyWhere: the person asked for the news of a new version (the
/// notification's click, the tray's top line, or the next opening of the
/// app where the click didn't come): the window, shown, opens them for
/// this version (`app_ports::update_announce`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UpdateNewsAsked {
    pub version: String,
}

/// DanyWhere: what the notice "New version installed" offers with its
/// button "Restart Now", at each change (`app_ports::package_replaced`);
/// the command `get_restart_now` answers the same at any time.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct RestartNowChanged(pub danywhere_core::updates::replaced::RestartNow);

/// DanyWhere: how far loading and installing an update are, at each
/// change (`app_ports::update_install`); the command `get_update_load`
/// answers the same at any time.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct UpdateLoadChanged(pub danywhere_core::updates::install::UpdateLoad);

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
    Toggled {
        id: i64,
        /// Whether the entry has its star now.
        saved: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct NoticesChanged {
    /// Every active notice, newest first.
    pub notices: Vec<Notice>,
    /// `None` when a notice was cleared (DanyWhere: or updated in place).
    pub raised: Option<Notice>,
    /// DanyWhere: the label of the one window that shows `raised` as it
    /// comes; every window keeps the list.
    pub tell_in: String,
}

/// DanyWhere: a place waits for the window labelled `window`, which takes
/// it with `take_asked_place` and shows it (`danywhere_core::places`,
/// `src/stores/navigationRequestStore.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct PlaceAsked {
    pub window: String,
}

/// DanyWhere: "Add to Text" or "Add to Context" was pressed with the window
/// labelled `window` in front, which answers with `answer_own_selection` and
/// the number `asked` (`danywhere_core::selection_request::own_window`,
/// `src/lib/ownSelection.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct OwnSelectionAsked {
    pub asked: u32,
    pub window: String,
}

/// DanyWhere: where a dictation with the selected model is transcribed now
/// (`danywhere_core::dictation_place`), or whom its text goes to
/// (`danywhere_core::words_go`), changed; the main window's footer
/// shows it (`src/components/footer/DictationPlace.tsx`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DictationPlaceChanged {
    /// `None` while there is nothing to say.
    pub place: Option<danywhere_core::dictation_place::DictationPlace>,
    /// Whom the line names as getting a dictation's text
    /// (`danywhere_core::words_go::line_recipients`); empty where it stays
    /// on this computer.
    pub text_to: Vec<danywhere_core::words_go::LineRecipient>,
    /// Whom the sentence one sees when pointing at the line adds as getting
    /// the text where the server can't (the way back,
    /// `danywhere_core::words_go::line_fallback`); `None` where there is
    /// none or the line names it already.
    pub text_fallback: Option<danywhere_core::words_go::LineRecipient>,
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

/// DanyWhere: the overlay's signs of where the dictation's audio and text go
/// changed (`danywhere_core::server_sign`, `danywhere_core::words_go::sign`);
/// only the overlay listens (`src/overlay/ServerSign.tsx`,
/// `src/overlay/TextSign.tsx`). Sent at each dictation's start and on
/// every change after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ServerSignChanged {
    /// `None`: this computer transcribes, no sign.
    pub sign: Option<danywhere_core::server_sign::ServerSign>,
    /// Where the text goes (➤), and whom the cloud's sentence and the signs
    /// of what goes along name (`danywhere_core::words_go::sign`).
    pub text: danywhere_core::words_go::TextSign,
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

/// DanyWhere: why the recording shows no words, as the overlay says it
/// (`danywhere_core::preview_hint`); none: nothing any more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct PreviewHintChanged {
    pub hint: Option<danywhere_core::preview_hint::PreviewHint>,
}

/// DanyWhere: whether the overlay offers "Insert" while a dictation waits for
/// a language model's answer (`danywhere_core::insert_now`). Two may arrive in
/// the wrong order: the one with the higher `turn` holds, and a click names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct InsertNowOffered {
    pub offered: bool,
    pub turn: u32,
}

/// DanyWhere: whether the overlay offers "Insert" while a recording runs that
/// no key ends with its text where it is (`danywhere_core::offered_recording`):
/// the number of the offer, which a click names; none: no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct RecordingInsertOffered {
    pub turn: Option<u32>,
}

/// DanyWhere: what the overlay says for a moment of a press that came to
/// nothing (`danywhere_core::key_hints`), sent before it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct KeyHintShown {
    pub hint: danywhere_core::key_hints::KeyHint,
}

/// DanyWhere: the state the workflow is in now, as the overlay says it for
/// a moment (`danywhere_core::circle_sign`), sent before it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CircleShown {
    pub sign: danywhere_core::circle_sign::CircleSign,
}

/// DanyWhere: the collected pieces changed
/// (`danywhere_core::context_collection::listing`): how many pieces each
/// collection, text and context, holds now, with how many characters, and
/// never a text. The settings' group asks for the list again
/// (`src/components/settings/collected-context/CollectedContextSettings.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct CollectedContextChanged {
    pub text: danywhere_core::context_collection::listing::ContextTally,
    pub context: danywhere_core::context_collection::listing::ContextTally,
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
    /// What "Undo" beside it brings back (`bring_back_from_overlay`);
    /// `None`: no such button.
    pub removal: Option<u32>,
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
    use danywhere_core::events::SignInFinished;
    use danywhere_core::notices::{NoticeCode, NoticeSource};
    use serde_json::{json, Value};
    use std::cell::RefCell;

    /// A bus that keeps what was put on it: each event's name and payload
    /// as the windows read them.
    #[derive(Default)]
    struct Recorded(RefCell<Vec<(&'static str, Value)>>);

    /// The window in front in these tests, another than the main one.
    const IN_FRONT: &str = "settings";

    impl Bus for Recorded {
        fn put<E: Event + Serialize + Clone>(&self, event: E) {
            let payload = serde_json::to_value(event).expect("a payload is plain data");
            self.0.borrow_mut().push((E::NAME, payload));
        }

        fn telling(&self) -> String {
            IN_FRONT.to_string()
        }
    }

    /// `event`'s name on the bus and its payload: exactly one event each.
    fn wire(event: CoreEvent) -> (&'static str, Value) {
        let bus = Recorded::default();
        deliver(event, &bus);
        let mut sent = bus.0.into_inner();
        assert_eq!(sent.len(), 1, "one event each");
        sent.remove(0)
    }

    fn entry(id: i64) -> HistoryEntry {
        HistoryEntry {
            text_parts: Vec::new(),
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
            recording_servers_unreadable: false,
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
        assert_eq!(ThemeChanged::NAME, "theme-changed");
        assert_eq!(UserThemeChanged::NAME, "user-theme-changed");
        assert_eq!(CheckForUpdates::NAME, "check-for-updates");
        assert_eq!(QuitAsked::NAME, "quit-asked");
        assert_eq!(UpdateAnnounced::NAME, "update-announced");
        assert_eq!(UnsavedInputAsked::NAME, "unsaved-input-asked");
        assert_eq!(OwnSelectionAsked::NAME, "own-selection-asked");
        assert_eq!(RestartNowChanged::NAME, "restart-now-changed");
        assert_eq!(UpdateNewsAsked::NAME, "update-news-asked");
        assert_eq!(
            crate::shortcut::handy_keys::HandyKeysEvent::NAME,
            "handy-keys-event"
        );
    }

    // A payload of one value is that value, as it was on the bus before;
    // one without a value is null, as `()` was.
    #[test]
    fn the_theme_and_update_events_carry_what_they_did() {
        assert_eq!(
            serde_json::to_value(ThemeChanged(Theme::Dark)).unwrap(),
            json!("dark")
        );
        assert_eq!(
            serde_json::to_value(UserThemeChanged(None)).unwrap(),
            json!(null)
        );
        assert_eq!(
            serde_json::to_value(UserThemeChanged(Some("a {}".into()))).unwrap(),
            json!("a {}")
        );
        assert_eq!(serde_json::to_value(CheckForUpdates).unwrap(), json!(null));
        assert_eq!(serde_json::to_value(QuitAsked).unwrap(), json!(null));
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
                json!({
                    "model_id": "local-llm:gemma",
                    "error": "no space",
                    "tell_in": IN_FRONT,
                })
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
    fn the_collected_context_says_both_tallies_only() {
        use danywhere_core::context_collection::listing::{CollectionTallies, ContextTally};
        assert_eq!(
            wire(CoreEvent::CollectedContextChanged(CollectionTallies {
                text: ContextTally {
                    pieces: 2,
                    chars: 1240,
                },
                context: ContextTally {
                    pieces: 3,
                    chars: 80,
                },
            })),
            (
                "collected-context-changed",
                json!({
                    "text": { "pieces": 2, "chars": 1240 },
                    "context": { "pieces": 3, "chars": 80 }
                })
            )
        );
    }

    #[test]
    fn another_layout_of_the_keyboard_is_told_by_name_alone() {
        assert_eq!(
            wire(CoreEvent::KeyLabelsChanged),
            ("key-labels-changed", json!(null))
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
            wire(CoreEvent::History(HistoryChange::Toggled {
                id: 10,
                saved: true
            }))
            .1,
            json!({ "action": "toggled", "id": 10, "saved": true })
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
            json!({ "notices": [expected.clone()], "raised": expected, "tell_in": IN_FRONT })
        );
        assert_eq!(
            wire(CoreEvent::NoticesChanged {
                notices: Vec::new(),
                raised: None,
            })
            .1,
            json!({ "notices": [], "raised": null, "tell_in": IN_FRONT })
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

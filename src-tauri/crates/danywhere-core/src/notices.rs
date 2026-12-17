//! Notices: how Handy reports a failure that happens in the background.
//! [`raise`] is the one way to do it; see "Error notices" in `AGENTS.md` for
//! how to add one.
//!
//! A dictation notice replaces the overlay, so a failure site calls [`raise`]
//! instead of hiding it. If another session owns the overlay by then, call
//! [`raise_without_overlay`].

use crate::events::{CoreEvent, EventSink};
use crate::surface::Surface;
use crate::tray_i18n::TrayStrings;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum NoticeLevel {
    /// Nothing came out, or Handy can't do its job.
    Error,
    /// The user got a result, but not the one they set up.
    Warning,
}

/// Each source has one slot in the store. Only dictation notices and those
/// of DanyWhere's own keys use the overlay: a file job finishes while the
/// user is doing something else, and `Model` is a switch the user made in
/// Settings or the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum NoticeSource {
    Dictation,
    File,
    Model,
    /// DanyWhere: the post-processing prompts (`prompt_frame`).
    Prompts,
    /// DanyWhere: what the start found in the settings file
    /// (`danywhere_storage::settings_disk`).
    SettingsFile,
    /// DanyWhere: writing the settings file; it ends when a write works
    /// again.
    SettingsSave,
    /// DanyWhere: the window's look for updates (`UpdateChecker.tsx`), so the
    /// tray says an update waits while the window is closed.
    Update,
    /// DanyWhere: the History database (`danywhere_storage::history_open`).
    History,
    /// DanyWhere: the package the app runs in (`package_fit`).
    Package,
    /// DanyWhere: the keys DanyWhere presses after a dictation's text
    /// (`own_keys`), apart from the dictation, whose own notice a later
    /// dictation's success ends; it ends when keys go out again.
    Keys,
}

/// The frontend maps each code to its text in `src/lib/notices.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum NoticeCode {
    TranscriptionFailed,
    PasteFailed,
    PasteBlockedElevated,
    NoMicrophone,
    MicrophoneSilent,
    MicPermissionDenied,
    RecordingFailed,
    ModelLoadFailed,
    NoModelSelected,
    PostProcessFailed,
    FileTranscriptionFailed,
    FilePostProcessFailed,
    /// Post-processing a History entry's transcript again failed; the entry
    /// is unchanged.
    HistoryPostProcessFailed,
    /// DanyWhere: the app in front was open before DanyWhere gave its
    /// services the dictation shortcuts, so the second press couldn't insert;
    /// the text went on the clipboard. Detail: the app's name.
    AppMissedShortcut,
    /// DanyWhere: prompts still have `${output}` or `<transcript>` tags,
    /// which the fixed frame makes unnecessary (`prompt_frame`). Detail:
    /// their names.
    OutdatedPrompts,
    /// DanyWhere: the post-processing model refused the profile's effort, so
    /// the text came at its default (`post_process_effort`). Detail: the
    /// model.
    PostProcessEffortRefused,
    /// DanyWhere: a dictation's spoken instruction couldn't be transcribed,
    /// so nothing was inserted; the text before it is the last transcript,
    /// which "Paste Last Transcript" and "Copy Last Transcript" reach
    /// (`dictation_flow`). Detail: the raw error.
    InstructionTranscriptionFailed,
    /// DanyWhere: the app in front was open before DanyWhere's input source
    /// became usable in it (its input source cache lacked the source), so
    /// the input method couldn't insert; the text waits for Paste Last
    /// Transcript (`input_method::app_caches`). Detail: the app's name.
    RestartAppForInputMethod,
    /// DanyWhere: a spoken instruction alone, nothing dictated, got nothing
    /// or no text back from post-processing, so nothing was inserted; the
    /// notice says whether pieces went along or there was nothing to work
    /// on (`dictation_flow::nothing_back`). Detail: `NothingBack::detail`.
    InstructionGaveNoText,
    /// DanyWhere: the settings file was unreadable, so it was set aside and
    /// the newest readable backup became the settings. Detail: where the
    /// unreadable file lies now.
    SettingsRestored,
    /// DanyWhere: the settings file was unreadable and no backup could be
    /// read, so it was set aside and the factory settings apply. Detail:
    /// where the unreadable file lies now.
    SettingsReset,
    /// DanyWhere: the settings can't be written, so changes may be lost when
    /// the app quits. Detail: the raw error.
    SettingsNotSaved,
    /// DanyWhere: a newer DanyWhere waits to be installed; the window's
    /// footer installs it ([`report_update`]). Detail: its version.
    UpdateAvailable,
    /// DanyWhere: History's database couldn't be read as one, so it was
    /// moved aside and History started empty
    /// (`danywhere_storage::history_open`). Detail: where the file is now.
    HistorySetAside,
    /// DanyWhere: History's database can't be opened now (another program
    /// holds it, or the folder isn't writable); dictating works without
    /// History, which is tried again on its next use. Detail: the file.
    HistoryUnavailable,
    /// DanyWhere: an internal error (a panic) stopped the dictation on the
    /// coordinator's thread; its take was dropped and the next one works
    /// (`transcription_coordinator`).
    DictationInterrupted,
    /// DanyWhere: a dictation's start was refused in the moment an update
    /// is installed and DanyWhere starts again
    /// (`updates::install`); nothing was recorded.
    RestartingForUpdate,
    /// DanyWhere: the recording broke off before the user ended it (the
    /// microphone failed, or the recording couldn't be stopped), and
    /// nothing came out of it (`dictation_flow::ports::RecordingFault`).
    RecordingInterrupted,
    /// DanyWhere: the microphone failed during the recording; what was said
    /// before it went in as usual, the rest is missing.
    RecordingCutShort,
    /// DanyWhere: the dictation's History entry couldn't be saved, so
    /// "Paste Last Transcript" still reaches the one before
    /// (`dictation_flow`; review of 2026-12-05, finding 24). Detail: why.
    HistoryNotSaved,
    /// DanyWhere: the dictation's recording couldn't be saved and checked,
    /// so its History entry was saved without it. Detail: why.
    RecordingNotSaved,
    /// DanyWhere: the DanyWhere server set in the settings didn't answer or
    /// couldn't run a recording, so this computer loaded the model and
    /// transcribed (`speech_server`). It ends when the server next takes a
    /// model.
    ServerDidNotTranscribe,
    /// DanyWhere: the DanyWhere server was to post-process a dictation and
    /// didn't, and the profile's provider did it from this computer, as the
    /// setting `server_post_processing_fallback` allows
    /// (`post_process_place`): the text came, but the dictation went to
    /// another provider than the one the user set up.
    ServerDidNotPostProcess,
    /// DanyWhere: the dictation's speech model has no files on this
    /// computer, and the server in use can't take it, or didn't transcribe
    /// it (`server_dictation`). Raised at the start, while the recording
    /// goes on to wait in History, and at the end instead of
    /// `TranscriptionFailed`. Detail: why, as an id
    /// (`server_dictation::ServerNeeded::id`).
    ServerNeededForDictation,
    /// DanyWhere: a speech model chosen in the settings is a file DanyWhere
    /// doesn't run any more (the user's 173 a, `model_families`): a Whisper
    /// file in GGML's old format or a model of another family, placed by
    /// hand. Raised at the start, once the choice has been given up. Detail:
    /// the models' names.
    ModelNoLongerSupported,
    /// DanyWhere: the app runs in the package for another processor (the
    /// Intel package on a Mac with Apple silicon, the x64 one on Windows on
    /// ARM), so this computer turns speech into text itself not at all (the
    /// Mac) or much slower (Windows) (`package_fit`). Raised at a start, once
    /// per version. Detail: the right package's id (`RightPackage::id`).
    WrongPackage,
    /// DanyWhere: the text went in, but a key DanyWhere was to press after
    /// it (an end shortcut's "Then a key press", `own_keys`) wasn't sent,
    /// or a shortcut took it from the application: a message may stand
    /// unsent in its field. Source `Keys`; the reason goes to the log.
    KeyNotSent,
}

impl NoticeCode {
    fn level(self) -> NoticeLevel {
        match self {
            Self::TranscriptionFailed
            | Self::PasteFailed
            | Self::PasteBlockedElevated
            | Self::NoMicrophone
            | Self::MicrophoneSilent
            | Self::MicPermissionDenied
            | Self::RecordingFailed
            | Self::ModelLoadFailed
            | Self::NoModelSelected
            | Self::FileTranscriptionFailed
            | Self::HistoryPostProcessFailed
            | Self::InstructionTranscriptionFailed
            | Self::InstructionGaveNoText
            | Self::SettingsReset
            | Self::SettingsNotSaved
            | Self::DictationInterrupted
            | Self::RestartingForUpdate
            | Self::RecordingInterrupted
            // No text comes, until the server takes the recording again.
            | Self::ServerNeededForDictation => NoticeLevel::Error,
            Self::PostProcessFailed
            | Self::FilePostProcessFailed
            | Self::AppMissedShortcut
            | Self::OutdatedPrompts
            | Self::PostProcessEffortRefused
            | Self::RestartAppForInputMethod
            | Self::SettingsRestored
            // Nothing failed, but the user runs an older DanyWhere than the
            // one they'd get; the tray's badge is what makes it seen.
            | Self::UpdateAvailable
            | Self::HistorySetAside
            | Self::HistoryUnavailable
            | Self::RecordingCutShort
            | Self::HistoryNotSaved
            | Self::RecordingNotSaved
            // The text came, from this computer instead of the server.
            | Self::ServerDidNotTranscribe
            // The text came, post-processed by the profile's provider
            // instead of the server.
            | Self::ServerDidNotPostProcess
            // Another model dictates, or none until the user picks one.
            | Self::ModelNoLongerSupported
            // DanyWhere runs, but not as fast or as fully as it would.
            | Self::WrongPackage
            // The text came, without the key after it.
            | Self::KeyNotSent => NoticeLevel::Warning,
        }
    }

    /// The same `errors.*Title` string the frontend shows (see `build.rs`).
    pub fn tray_title(self, strings: &TrayStrings) -> &str {
        match self {
            Self::TranscriptionFailed => &strings.transcription_failed_title,
            Self::PasteFailed => &strings.paste_failed_title,
            Self::PasteBlockedElevated => &strings.paste_blocked_elevated_title,
            Self::NoMicrophone => &strings.no_input_device_title,
            Self::MicrophoneSilent => &strings.microphone_silent_title,
            Self::MicPermissionDenied => &strings.mic_permission_denied_title,
            Self::RecordingFailed => &strings.recording_failed_title,
            Self::ModelLoadFailed => &strings.model_load_failed_title,
            Self::NoModelSelected => &strings.no_model_selected_title,
            Self::PostProcessFailed => &strings.post_process_failed_title,
            Self::FileTranscriptionFailed => &strings.file_transcription_failed_title,
            Self::FilePostProcessFailed => &strings.file_post_process_failed_title,
            Self::HistoryPostProcessFailed => &strings.history_post_process_failed_title,
            Self::AppMissedShortcut => &strings.app_missed_shortcut_title,
            Self::OutdatedPrompts => &strings.outdated_prompts_title,
            Self::PostProcessEffortRefused => &strings.post_process_effort_refused_title,
            Self::InstructionTranscriptionFailed => &strings.instruction_transcription_failed_title,
            Self::RestartAppForInputMethod => &strings.restart_app_for_input_method_title,
            Self::InstructionGaveNoText => &strings.instruction_gave_no_text_title,
            Self::SettingsRestored => &strings.settings_restored_title,
            Self::SettingsReset => &strings.settings_reset_title,
            Self::SettingsNotSaved => &strings.settings_not_saved_title,
            Self::UpdateAvailable => &strings.update_available_title,
            Self::HistorySetAside => &strings.history_set_aside_title,
            Self::HistoryUnavailable => &strings.history_unavailable_title,
            Self::DictationInterrupted => &strings.dictation_interrupted_title,
            Self::RestartingForUpdate => &strings.restarting_for_update_title,
            Self::RecordingInterrupted => &strings.recording_interrupted_title,
            Self::RecordingCutShort => &strings.recording_cut_short_title,
            Self::HistoryNotSaved => &strings.history_not_saved_title,
            Self::RecordingNotSaved => &strings.recording_not_saved_title,
            Self::ServerDidNotTranscribe => &strings.server_did_not_transcribe_title,
            Self::ServerDidNotPostProcess => &strings.server_did_not_post_process_title,
            Self::ServerNeededForDictation => &strings.server_needed_for_dictation_title,
            Self::ModelNoLongerSupported => &strings.model_no_longer_supported_title,
            Self::WrongPackage => &strings.wrong_package_title,
            Self::KeyNotSent => &strings.key_not_sent_title,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Notice {
    pub code: NoticeCode,
    pub level: NoticeLevel,
    pub source: NoticeSource,
    /// What only Rust knows, such as a model name or a raw error.
    pub detail: Option<String>,
}

impl Notice {
    pub fn new(code: NoticeCode, source: NoticeSource) -> Self {
        Self {
            code,
            level: code.level(),
            source,
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<Option<String>>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// The active notices, newest first, and, for a problem report, the code
/// and source of the last error and the last warning raised, kept in memory
/// only.
#[derive(Default)]
pub struct NoticeStore(Mutex<Vec<Notice>>, Mutex<KeptForReport>);

/// The last error and warning raised, by code and source.
#[derive(Default, Clone, Copy)]
struct KeptForReport {
    error: Option<(NoticeCode, NoticeSource)>,
    warning: Option<(NoticeCode, NoticeSource)>,
}

impl NoticeStore {
    fn lock(&self) -> MutexGuard<'_, Vec<Notice>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self) -> KeptForReport {
        *self.1.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep_for_report(&self, notice: &Notice) {
        if notice.code == NoticeCode::UpdateAvailable {
            return;
        }
        let mut kept = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = match notice.level {
            NoticeLevel::Error => &mut kept.error,
            NoticeLevel::Warning => &mut kept.warning,
        };
        *slot = Some((notice.code, notice.source));
    }

    /// Replaces the source's previous notice with `notice` and tells
    /// `events`.
    pub fn raise(&self, events: &dyn EventSink, notice: Notice) {
        self.keep_for_report(&notice);
        let mut active = self.lock();
        insert(&mut active, notice.clone());
        publish(events, &active, Some(notice));
    }

    /// DanyWhere: replaces the active notice with the same source and code
    /// in its place and tells `events`; whether there was one.
    pub fn update(&self, events: &dyn EventSink, notice: Notice) -> bool {
        let mut active = self.lock();
        let updated = replace_active(&mut active, notice);
        if updated {
            publish(events, &active, None);
        }
        updated
    }

    /// Removes the source's notice, if it has `code` when one is given, and
    /// tells `events`; whether one was removed.
    pub fn clear(
        &self,
        events: &dyn EventSink,
        source: NoticeSource,
        code: Option<NoticeCode>,
    ) -> bool {
        let mut active = self.lock();
        let cleared = remove(&mut active, source, code);
        if cleared {
            publish(events, &active, None);
        }
        cleared
    }
}

fn insert(active: &mut Vec<Notice>, notice: Notice) {
    remove(active, notice.source, None);
    active.insert(0, notice);
}

/// Removes the source's notice, if it has `code` when one is given. Returns
/// whether one was removed.
fn remove(active: &mut Vec<Notice>, source: NoticeSource, code: Option<NoticeCode>) -> bool {
    let before = active.len();
    active.retain(|notice| notice.source != source || code.is_some_and(|code| notice.code != code));
    active.len() != before
}

/// DanyWhere: replaces the active notice that has the same source and code,
/// in its place. Returns whether there was one.
fn replace_active(active: &mut [Notice], notice: Notice) -> bool {
    match active
        .iter_mut()
        .find(|old| old.source == notice.source && old.code == notice.code)
    {
        Some(old) => {
            *old = notice;
            true
        }
        None => false,
    }
}

/// The notice the tray shows: the newest at the highest level.
fn headline(active: &[Notice]) -> Option<&Notice> {
    active
        .iter()
        .find(|notice| notice.level == NoticeLevel::Error)
        .or(active.first())
}

/// Sent under the store's lock, so the last event always matches the store.
fn publish(events: &dyn EventSink, active: &[Notice], raised: Option<Notice>) {
    events.send(CoreEvent::NoticesChanged {
        notices: active.to_vec(),
        raised,
    });
}

/// [`raise`] with the store, the event sink and the surface passed in.
pub fn raise_in(
    store: &NoticeStore,
    events: &dyn EventSink,
    surface: &dyn Surface,
    notice: Notice,
) {
    if matches!(notice.source, NoticeSource::Dictation | NoticeSource::Keys) {
        surface.show_overlay_notice(&notice);
    }
    raise_without_overlay_in(store, events, surface, notice);
}

/// [`raise_without_overlay`] with the store, the event sink and the surface
/// passed in.
pub fn raise_without_overlay_in(
    store: &NoticeStore,
    events: &dyn EventSink,
    surface: &dyn Surface,
    notice: Notice,
) {
    store.raise(events, notice);
    surface.refresh_tray();
}

/// [`update_if_active`] with the store, the event sink and the surface
/// passed in; whether a notice was updated.
pub fn update_if_active_in(
    store: &NoticeStore,
    events: &dyn EventSink,
    surface: &dyn Surface,
    notice: Notice,
) -> bool {
    let updated = store.update(events, notice);
    if updated {
        surface.refresh_tray();
    }
    updated
}

/// [`clear_matching`] with the store, the event sink and the surface passed
/// in; whether a notice was cleared.
pub fn clear_matching_in(
    store: &NoticeStore,
    events: &dyn EventSink,
    surface: &dyn Surface,
    source: NoticeSource,
    code: Option<NoticeCode>,
) -> bool {
    let cleared = store.clear(events, source, code);
    if cleared {
        surface.refresh_tray();
    }
    cleared
}

/// Where a notice goes: the store of active notices, the window (events)
/// and the overlay and the tray (surface). A port (strand W4b): the app
/// gives its state, a test its fakes.
pub trait NoticeStoreHost: EventSink + Surface {
    fn notice_store(&self) -> &NoticeStore;
}

/// Replaces the source's previous notice. A dictation notice also replaces the
/// overlay.
pub fn raise<A: NoticeStoreHost>(app: &A, notice: Notice) {
    raise_in(app.notice_store(), app, app, notice);
}

/// [`raise`] for a failure that isn't the session on the overlay, such as a
/// late paste from an earlier one.
pub fn raise_without_overlay<A: NoticeStoreHost>(app: &A, notice: Notice) {
    raise_without_overlay_in(app.notice_store(), app, app, notice);
}

/// DanyWhere: updates the active notice with the same source and code in
/// place, without popping it up again. Nothing happens without one, e.g.
/// after the user dismissed it.
pub fn update_if_active<A: NoticeStoreHost>(app: &A, notice: Notice) {
    update_if_active_in(app.notice_store(), app, app, notice);
}

/// Call when `source` next succeeds, before raising anything about that run.
pub fn clear<A: NoticeStoreHost>(app: &A, source: NoticeSource) {
    clear_matching(app, source, None);
}

/// Clears the source's notice, but only if it has `code` when one is given.
pub fn clear_matching<A: NoticeStoreHost>(app: &A, source: NoticeSource, code: Option<NoticeCode>) {
    clear_matching_in(app.notice_store(), app, app, source, code);
}

/// [`report_update`] with the store, the event sink and the surface passed
/// in.
pub fn report_update_in(
    store: &NoticeStore,
    events: &dyn EventSink,
    surface: &dyn Surface,
    version: Option<String>,
) {
    match version {
        Some(version) => raise_without_overlay_in(
            store,
            events,
            surface,
            Notice::new(NoticeCode::UpdateAvailable, NoticeSource::Update).with_detail(version),
        ),
        None => {
            clear_matching_in(
                store,
                events,
                surface,
                NoticeSource::Update,
                Some(NoticeCode::UpdateAvailable),
            );
        }
    }
}

/// DanyWhere: what the window's look for updates found: the version waiting
/// to be installed, or none. A found one is a notice of its own source, so
/// the tray shows it while the window is closed; none ends it.
pub fn report_update<A: NoticeStoreHost>(app: &A, version: Option<String>) {
    report_update_in(app.notice_store(), app, app, version);
}

/// The notice the tray names: the newest at the highest level.
pub fn tray_headline(store: &NoticeStore) -> Option<Notice> {
    headline(&store.lock()).cloned()
}

/// DanyWhere: the notice "Report a problem" names
/// (`problem_report`): of the notices still active the newest error, else
/// the newest warning; where none is active, the newest error raised while
/// the app runs, else the newest warning, kept after the notice ended or
/// was dismissed. Never "Update available"; its code and source only, never
/// its detail.
pub fn for_report(store: &NoticeStore) -> Option<Notice> {
    let active: Vec<(NoticeCode, NoticeSource, NoticeLevel)> = store
        .lock()
        .iter()
        .filter(|notice| notice.code != NoticeCode::UpdateAvailable)
        .map(|notice| (notice.code, notice.source, notice.level))
        .collect();
    let newest_at = |level: NoticeLevel| {
        active
            .iter()
            .find(|(_, _, at)| *at == level)
            .map(|(code, source, _)| (*code, *source))
    };
    let kept = store.kept();
    newest_at(NoticeLevel::Error)
        .or_else(|| newest_at(NoticeLevel::Warning))
        .or(kept.error)
        .or(kept.warning)
        .map(|(code, source)| Notice::new(code, source))
}

/// The active notices, newest first.
pub fn active(store: &NoticeStore) -> Vec<Notice> {
    store.lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::testing::RecordingSink;
    use crate::surface::testing::{RecordingSurface, SurfaceCall};
    use std::sync::Arc;

    // DanyWhere: "Report a problem" names the notice the problem is about: an error
    // before a warning, never "Update available", and still after the
    // notice ended or was dismissed; its code and source only.
    #[test]
    fn the_notice_for_a_report_is_the_newest_error_kept_after_it_ended() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        assert_eq!(for_report(&store), None);

        store.raise(&sink, dictation(NoticeCode::RecordingCutShort));
        assert_eq!(
            for_report(&store),
            Some(dictation(NoticeCode::RecordingCutShort))
        );

        store.raise(
            &sink,
            dictation(NoticeCode::TranscriptionFailed).with_detail(Some("/home/anna".into())),
        );
        store.raise(
            &sink,
            Notice::new(NoticeCode::UpdateAvailable, NoticeSource::Update)
                .with_detail(Some("0.12.0".into())),
        );
        store.raise(&sink, file(NoticeCode::FilePostProcessFailed));
        assert_eq!(
            for_report(&store),
            Some(dictation(NoticeCode::TranscriptionFailed)),
            "the error before the update and the later warning, without its detail"
        );

        // The next dictation that works ends the notice, and the warning
        // goes too; the report keeps the error.
        store.clear(&sink, NoticeSource::Dictation, None);
        store.clear(&sink, NoticeSource::File, None);
        assert_eq!(
            for_report(&store),
            Some(dictation(NoticeCode::TranscriptionFailed))
        );

        store.raise(&sink, file(NoticeCode::FileTranscriptionFailed));
        assert_eq!(
            for_report(&store),
            Some(file(NoticeCode::FileTranscriptionFailed))
        );
    }

    #[test]
    fn an_update_alone_is_no_notice_for_a_report() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        store.raise(
            &sink,
            Notice::new(NoticeCode::UpdateAvailable, NoticeSource::Update),
        );
        assert_eq!(for_report(&store), None);
    }

    // A notice still active comes before one kept: an error of days ago
    // doesn't hide the warning of a moment ago.
    #[test]
    fn the_notice_for_a_report_is_an_active_one_before_one_kept() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        store.raise(&sink, dictation(NoticeCode::TranscriptionFailed));
        store.clear(&sink, NoticeSource::Dictation, None);
        store.raise(&sink, file(NoticeCode::FilePostProcessFailed));
        assert_eq!(
            for_report(&store),
            Some(file(NoticeCode::FilePostProcessFailed)),
            "the warning still active, not the error that ended"
        );

        // Among the active ones an error comes before a warning, and the
        // update is none of them.
        store.raise(&sink, dictation(NoticeCode::RecordingCutShort));
        store.raise(
            &sink,
            Notice::new(NoticeCode::UpdateAvailable, NoticeSource::Update),
        );
        store.raise(&sink, file(NoticeCode::FileTranscriptionFailed));
        assert_eq!(
            for_report(&store),
            Some(file(NoticeCode::FileTranscriptionFailed))
        );

        // Once nothing is active, the kept error again.
        store.clear(&sink, NoticeSource::File, None);
        store.clear(&sink, NoticeSource::Dictation, None);
        assert_eq!(
            for_report(&store),
            Some(file(NoticeCode::FileTranscriptionFailed))
        );
    }

    // DanyWhere: the overlay and the tray go through the `Surface` port
    // (step 1d2): a dictation notice replaces the overlay, any other
    // doesn't, and every change the store takes redraws the tray.
    #[test]
    fn a_dictation_notice_replaces_the_overlay_and_redraws_the_tray() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        let notice = dictation(NoticeCode::PasteFailed);
        raise_in(&store, &sink, &surface, notice.clone());
        assert_eq!(
            surface.take(),
            vec![SurfaceCall::OverlayNotice(notice), SurfaceCall::RefreshTray]
        );
    }

    #[test]
    fn a_notice_from_elsewhere_leaves_the_overlay_alone() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        raise_in(
            &store,
            &sink,
            &surface,
            file(NoticeCode::FileTranscriptionFailed),
        );
        assert_eq!(surface.take(), vec![SurfaceCall::RefreshTray]);
    }

    #[test]
    fn a_notice_raised_without_overlay_only_redraws_the_tray() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        raise_without_overlay_in(&store, &sink, &surface, dictation(NoticeCode::PasteFailed));
        assert_eq!(surface.take(), vec![SurfaceCall::RefreshTray]);
    }

    #[test]
    fn an_update_or_clear_redraws_the_tray_only_when_it_found_its_notice() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        let pasted = dictation(NoticeCode::PasteFailed);
        assert!(!update_if_active_in(
            &store,
            &sink,
            &surface,
            pasted.clone()
        ));
        assert!(!clear_matching_in(
            &store,
            &sink,
            &surface,
            NoticeSource::Dictation,
            None
        ));
        assert_eq!(surface.take(), vec![]);

        store.raise(&sink, pasted.clone());
        assert!(update_if_active_in(&store, &sink, &surface, pasted));
        assert!(clear_matching_in(
            &store,
            &sink,
            &surface,
            NoticeSource::Dictation,
            None
        ));
        assert_eq!(
            surface.take(),
            vec![SurfaceCall::RefreshTray, SurfaceCall::RefreshTray]
        );
    }

    fn dictation(code: NoticeCode) -> Notice {
        Notice::new(code, NoticeSource::Dictation)
    }

    // DanyWhere: a found update reaches the tray as a notice of its own,
    // with its version, and leaves the overlay alone; when none waits any
    // more, it ends (review finding 18).
    #[test]
    fn a_found_update_is_a_notice_for_the_tray_until_none_waits() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        report_update_in(&store, &sink, &surface, Some("0.9.1".into()));
        assert_eq!(
            active(&store),
            vec![
                Notice::new(NoticeCode::UpdateAvailable, NoticeSource::Update)
                    .with_detail(Some("0.9.1".to_string()))
            ]
        );
        assert_eq!(surface.take(), vec![SurfaceCall::RefreshTray]);

        report_update_in(&store, &sink, &surface, None);
        assert_eq!(active(&store), vec![]);
        assert_eq!(surface.take(), vec![SurfaceCall::RefreshTray]);
    }

    #[test]
    fn no_update_leaves_another_sources_notice_alone() {
        let (store, sink, surface) = (
            NoticeStore::default(),
            RecordingSink::default(),
            RecordingSurface::default(),
        );
        let pasted = dictation(NoticeCode::PasteFailed);
        store.raise(&sink, pasted.clone());
        report_update_in(&store, &sink, &surface, None);
        assert_eq!(active(&store), vec![pasted]);
    }

    #[test]
    fn an_app_to_restart_for_the_input_method_is_a_warning() {
        // The text came: it waits for Paste Last Transcript instead of
        // being inserted.
        assert_eq!(
            dictation(NoticeCode::RestartAppForInputMethod).level,
            NoticeLevel::Warning
        );
    }

    #[test]
    fn an_instruction_that_gave_no_text_is_an_error() {
        // Nothing came out: nothing was inserted.
        assert_eq!(
            dictation(NoticeCode::InstructionGaveNoText).level,
            NoticeLevel::Error
        );
    }

    #[test]
    fn a_missed_shortcut_is_a_warning() {
        // The user got the text, on the clipboard instead of inserted.
        assert_eq!(
            dictation(NoticeCode::AppMissedShortcut).level,
            NoticeLevel::Warning
        );
    }

    fn file(code: NoticeCode) -> Notice {
        Notice::new(code, NoticeSource::File)
    }

    #[test]
    fn each_source_keeps_only_its_newest_notice_newest_first() {
        let mut active = Vec::new();
        insert(&mut active, dictation(NoticeCode::PasteFailed));
        insert(&mut active, file(NoticeCode::FileTranscriptionFailed));
        insert(&mut active, dictation(NoticeCode::PostProcessFailed));

        assert_eq!(
            active,
            vec![
                dictation(NoticeCode::PostProcessFailed),
                file(NoticeCode::FileTranscriptionFailed),
            ]
        );
    }

    #[test]
    fn a_refused_effort_is_a_warning() {
        // The text came, at the model's default instead of the chosen effort.
        assert_eq!(
            NoticeCode::PostProcessEffortRefused.level(),
            NoticeLevel::Warning
        );
    }

    #[test]
    fn no_model_selected_is_an_error() {
        assert_eq!(NoticeCode::NoModelSelected.level(), NoticeLevel::Error);
    }

    #[test]
    fn clearing_removes_only_that_source() {
        let mut active = vec![file(NoticeCode::FileTranscriptionFailed)];

        assert!(!remove(&mut active, NoticeSource::Dictation, None));
        assert!(remove(&mut active, NoticeSource::File, None));
        assert!(active.is_empty());
    }

    #[test]
    fn dismissing_spares_a_newer_notice_from_the_same_source() {
        let mut active = vec![dictation(NoticeCode::PasteFailed)];

        let stale = Some(NoticeCode::PostProcessFailed);
        assert!(!remove(&mut active, NoticeSource::Dictation, stale));
        assert_eq!(active, vec![dictation(NoticeCode::PasteFailed)]);

        let shown = Some(NoticeCode::PasteFailed);
        assert!(remove(&mut active, NoticeSource::Dictation, shown));
        assert!(active.is_empty());
    }

    #[test]
    fn an_update_replaces_only_an_active_notice_with_that_code_in_its_place() {
        let mut active = vec![
            dictation(NoticeCode::PasteFailed),
            file(NoticeCode::FileTranscriptionFailed),
        ];
        assert!(!replace_active(
            &mut active,
            file(NoticeCode::FilePostProcessFailed)
        ));
        assert_eq!(active[1], file(NoticeCode::FileTranscriptionFailed));

        let updated =
            file(NoticeCode::FileTranscriptionFailed).with_detail("new detail".to_string());
        assert!(replace_active(&mut active, updated.clone()));
        assert_eq!(active, vec![dictation(NoticeCode::PasteFailed), updated]);

        assert!(!replace_active(&mut [], dictation(NoticeCode::PasteFailed)));
    }

    #[test]
    fn headline_prefers_an_older_error_to_a_newer_warning() {
        let mut active = Vec::new();
        assert_eq!(headline(&active), None);

        insert(&mut active, file(NoticeCode::FileTranscriptionFailed));
        insert(&mut active, dictation(NoticeCode::PostProcessFailed));
        assert_eq!(
            headline(&active),
            Some(&file(NoticeCode::FileTranscriptionFailed))
        );
    }

    // Every change of the store goes to the sink, sent under the store's
    // lock: the notices after the change, and the notice just raised.
    #[test]
    fn every_change_tells_the_sink_the_notices_after_it() {
        let store = NoticeStore::default();
        let sink = RecordingSink::default();
        let pasted = dictation(NoticeCode::PasteFailed);
        let filed = file(NoticeCode::FileTranscriptionFailed);

        store.raise(&sink, pasted.clone());
        store.raise(&sink, filed.clone());
        assert_eq!(
            sink.take(),
            vec![
                CoreEvent::NoticesChanged {
                    notices: vec![pasted.clone()],
                    raised: Some(pasted.clone()),
                },
                CoreEvent::NoticesChanged {
                    notices: vec![filed.clone(), pasted.clone()],
                    raised: Some(filed.clone()),
                },
            ]
        );

        let detailed = filed.clone().with_detail("detail".to_string());
        assert!(store.update(&sink, detailed.clone()));
        assert_eq!(
            sink.take(),
            vec![CoreEvent::NoticesChanged {
                notices: vec![detailed.clone(), pasted.clone()],
                raised: None,
            }]
        );

        assert!(store.clear(&sink, NoticeSource::Dictation, None));
        assert_eq!(
            sink.take(),
            vec![CoreEvent::NoticesChanged {
                notices: vec![detailed],
                raised: None,
            }]
        );
    }

    #[test]
    fn nothing_is_sent_when_nothing_changed() {
        let store = NoticeStore::default();
        let sink = RecordingSink::default();
        assert!(!store.update(&sink, dictation(NoticeCode::PasteFailed)));
        assert!(!store.clear(&sink, NoticeSource::File, None));
        store.raise(&sink, dictation(NoticeCode::PasteFailed));
        sink.take();
        let stale = Some(NoticeCode::PostProcessFailed);
        assert!(!store.clear(&sink, NoticeSource::Dictation, stale));
        assert!(sink.take().is_empty());
    }

    // Threads raising and clearing at once: the last event sent is the
    // store as it ends up, since each is sent under the lock.
    #[test]
    fn the_last_event_matches_the_store_when_threads_race() {
        let store = Arc::new(NoticeStore::default());
        let sink = Arc::new(RecordingSink::default());
        let threads: Vec<_> = [
            NoticeSource::Dictation,
            NoticeSource::File,
            NoticeSource::Model,
        ]
        .into_iter()
        .map(|source| {
            let store = Arc::clone(&store);
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || {
                for round in 0..200 {
                    if round % 3 == 2 {
                        store.clear(sink.as_ref(), source, None);
                    } else {
                        store.raise(
                            sink.as_ref(),
                            Notice::new(NoticeCode::PasteFailed, source)
                                .with_detail(round.to_string()),
                        );
                    }
                }
            })
        })
        .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let events = sink.take();
        let Some(CoreEvent::NoticesChanged { notices, .. }) = events.last() else {
            panic!("no notices sent: {} events", events.len());
        };
        assert_eq!(notices, &*store.lock());
    }
}

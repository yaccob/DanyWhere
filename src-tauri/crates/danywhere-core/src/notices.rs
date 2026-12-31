//! Notices: how Handy reports a failure that happens in the background.
//! [`raise`] is the one way to do it; see "Error notices" in `AGENTS.md` for
//! how to add one.
//!
//! A dictation notice replaces the overlay, so a failure site calls [`raise`]
//! instead of hiding it. If another session owns the overlay by then, call
//! [`raise_without_overlay`].

use crate::events::{CoreEvent, EventSink};
use crate::speech_failure::SpeechFailure;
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

/// DanyWhere: whether the person can put right what a notice says, or it is
/// a fault of DanyWhere's own, which the notice's panel offers to report
/// ("Report a problem", `problem_report`). [`NoticeCode::cause`] is the one
/// place that sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum NoticeCause {
    /// The person can put it right (a microphone, a key, a model, a server
    /// that is away, a field that takes no text), or nothing is wrong.
    Person,
    /// A fault of the app: the person can do nothing about it but tell us.
    App,
}

/// DanyWhere: where a failure that shares its code with others came from,
/// where that decides whose it is ([`NoticeCode::cause`]): the raising
/// site says what happened, the core alone sorts it. Not for the window,
/// which gets the notice's cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeOrigin {
    /// The microphone or the system's sound: a device unplugged, gone,
    /// busy, silent or stalled, access refused, the sound server
    /// restarted, the platform's own error.
    Microphone,
    /// DanyWhere's own recorder: its audio processing panicked or stalled,
    /// it was asked out of order or for a format or channel the library
    /// can't give, or a recording couldn't be stopped
    /// (`dictation_flow::ports::RecordingFault::StopFailed`).
    Recorder,
    /// The steps after a dictation's text, which this version can't run
    /// (`end_run`): the text stays in History.
    EndSteps,
    /// DanyWhere's own way to press keys broke: its lock poisoned by a
    /// panic, the main thread gone, a paste method it doesn't know
    /// (`insertion::InsertError::ours`).
    KeysInside,
    /// The speech model has no files on this computer or isn't known any
    /// more (never downloaded, deleted, a profile's choice that went):
    /// the person downloads or chooses one
    /// (`speech_failure::ModelMissing`).
    ModelMissing,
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
    /// DanyWhere: the package replaced on disk while DanyWhere runs
    /// (`updates::replaced`), apart from `Package`, so neither notice
    /// takes the other's place.
    Replaced,
    /// DanyWhere: the keys DanyWhere presses after a dictation's text
    /// (`own_keys`), apart from the dictation, whose own notice a later
    /// dictation's success ends; it ends when keys go out again.
    Keys,
}

/// DanyWhere: declares an enum and, from the same list, its `ALL`, every
/// variant in the order of the enum, so none can be left out of it
/// ([`NoticeCode::ALL`], [`WindowFault::ALL`]).
macro_rules! enum_with_all {
    ($(#[$meta:meta])* pub enum $name:ident { $($(#[$variant_meta:meta])* $variant:ident,)* }) => {
        $(#[$meta])*
        pub enum $name { $($(#[$variant_meta])* $variant,)* }

        impl $name {
            /// Every variant, in the order of the enum.
            pub const ALL: &'static [$name] = &[$(Self::$variant,)*];
        }
    };
}

enum_with_all! {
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
    /// DanyWhere: the word lists' name check was asked and failed
    /// (`word_check_failure`), so the text went in as heard. Detail: the
    /// kind of failure as an id (`FailureKind::id`), never a word of the
    /// provider's or of the text.
    WordListCheckFailed,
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
    /// DanyWhere: another version replaced DanyWhere's package on disk
    /// while it ran (Homebrew, apt, dnf), and the restart into it waits
    /// until nothing runs and the settings window is closed
    /// (`updates::replaced`). Source `Replaced`. Detail: the version.
    PackageReplaced,
    /// DanyWhere: another version replaced DanyWhere's package on disk
    /// while it ran, and DanyWhere's restarts into it were given up too
    /// often (a starter that didn't start, an app that didn't end,
    /// `updates::replaced::RESTART_TRIES_AT_MOST`): it doesn't start again
    /// as it by itself; the person quits and opens it. Source `Replaced`.
    /// Detail: the version.
    PackageReplacedNoRestart,
    /// DanyWhere: the text went in, but a key DanyWhere was to press after
    /// it (an end shortcut's "Then a key press", `own_keys`) wasn't sent,
    /// or a shortcut took it from the application: a message may stand
    /// unsent in its field. Source `Keys`; the reason goes to the log.
    KeyNotSent,
    /// DanyWhere: as [`Self::KeyNotSent`], where no text went in before the
    /// key: one pressed before the text, during the recording, or at an end
    /// that inserts nothing. Source `Keys`.
    KeyNotSentWithoutText,
}
}

impl NoticeCode {
    /// Whether the person can put it right or it is the app's fault, by
    /// the code and, for the failures of the speech helper, the detail's
    /// [`SpeechFailure`](crate::speech_failure::SpeechFailure) id, and for
    /// a code several failures share, where it came from (`origin`).
    pub fn cause(self, detail: Option<&str>, origin: Option<NoticeOrigin>) -> NoticeCause {
        use NoticeCause::{App, Person};
        match self {
            // The detail is a `SpeechFailure` id where the person can be
            // told what helps, else the raw error. Too little memory, a
            // damaged file and a computer that runs no speech models are
            // theirs to put right; a helper that is missing from the
            // installation, one that ended, hung or failed otherwise, and
            // an error nobody foresaw are ours.
            Self::TranscriptionFailed
            | Self::ModelLoadFailed
            | Self::FileTranscriptionFailed
            | Self::InstructionTranscriptionFailed => {
                // A model that isn't there (not downloaded, deleted, none
                // chosen) is the person's to download or choose, told by
                // the error's kind (`speech_failure::ModelMissing`), never
                // by its words.
                if origin == Some(NoticeOrigin::ModelMissing) {
                    return Person;
                }
                match detail.and_then(SpeechFailure::of_id) {
                    Some(
                        SpeechFailure::TooLittleMemory
                        | SpeechFailure::FileDamaged
                        | SpeechFailure::NotThisComputer,
                    ) => Person,
                    // A helper missing from the installation is a package
                    // we built or an update we shipped that left it out:
                    // installing again gets round it, but only we can
                    // mend it, so we want to hear of it.
                    Some(SpeechFailure::HelperMissing | SpeechFailure::Other) | None => App,
                }
            }
            // The paste: Accessibility, a typing tool, a field that takes no
            // text, another window in front; ours where the end's steps
            // can't run or our own way of pressing keys broke.
            Self::PasteFailed => match origin {
                Some(NoticeOrigin::EndSteps | NoticeOrigin::KeysInside) => App,
                Some(
                    NoticeOrigin::Microphone | NoticeOrigin::Recorder | NoticeOrigin::ModelMissing,
                )
                | None => Person,
            },
            // A microphone that couldn't start: the device or the system's
            // sound, else our own recorder.
            Self::RecordingFailed => match origin {
                Some(NoticeOrigin::Recorder) => App,
                Some(
                    NoticeOrigin::Microphone
                    | NoticeOrigin::EndSteps
                    | NoticeOrigin::KeysInside
                    | NoticeOrigin::ModelMissing,
                )
                | None => Person,
            },
            // A recording that broke off and gave nothing: the microphone
            // that failed is the person's to look at (the notice says
            // so), a recording that couldn't be stopped or whose audio
            // processing failed is ours, and so is one nobody said why.
            Self::RecordingInterrupted => match origin {
                Some(NoticeOrigin::Microphone) => Person,
                Some(
                    NoticeOrigin::Recorder
                    | NoticeOrigin::EndSteps
                    | NoticeOrigin::KeysInside
                    | NoticeOrigin::ModelMissing,
                )
                | None => App,
            },
            // The provider, its key, the time limit or the server are the
            // person's to look at; an answer DanyWhere can't read is ours.
            Self::WordListCheckFailed => {
                if detail == Some(crate::word_check_failure::FailureKind::Unreadable.id()) {
                    App
                } else {
                    Person
                }
            }
            // A window run as administrator.
            Self::PasteBlockedElevated
            // The microphone: none, silent, not allowed, or one that failed
            // while recording, what was said before it kept.
            | Self::NoMicrophone
            | Self::MicrophoneSilent
            | Self::MicPermissionDenied
            | Self::RecordingCutShort
            // A model to choose, or one that went.
            | Self::NoModelSelected
            | Self::ModelNoLongerSupported
            // The provider, its key, its model, its credit or the net
            // (`post_process_failure::FailureReason`), or the person's own
            // prompts and choices.
            | Self::PostProcessFailed
            | Self::FilePostProcessFailed
            | Self::HistoryPostProcessFailed
            | Self::OutdatedPrompts
            | Self::PostProcessEffortRefused
            | Self::InstructionGaveNoText
            // An app to start again, a key held or another window in front.
            | Self::AppMissedShortcut
            | Self::RestartAppForInputMethod
            | Self::KeyNotSent
            | Self::KeyNotSentWithoutText
            // A server that is away, busy or doesn't let the person in.
            | Self::ServerDidNotTranscribe
            | Self::ServerDidNotPostProcess
            | Self::ServerNeededForDictation
            // Another program holds History, tried again at its next use.
            | Self::HistoryUnavailable
            // The right package to download.
            | Self::WrongPackage
            // Nothing is wrong.
            | Self::UpdateAvailable
            | Self::RestartingForUpdate
            | Self::PackageReplaced => Person,
            // The new version lies there; DanyWhere's own restart into it
            // didn't work.
            Self::PackageReplacedNoRestart => App,
            // The settings or History couldn't be read or written, a panic
            // stopped the dictation, or the recording couldn't be saved:
            // nothing the person did, and nothing they can do.
            Self::SettingsRestored
            | Self::SettingsReset
            | Self::SettingsNotSaved
            | Self::HistorySetAside
            | Self::HistoryNotSaved
            | Self::RecordingNotSaved
            | Self::DictationInterrupted => App,
        }
    }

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
            | Self::WordListCheckFailed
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
            // The new version runs once DanyWhere restarts by itself.
            | Self::PackageReplaced
            // The new version runs once the person opens DanyWhere again.
            | Self::PackageReplacedNoRestart
            // The text came, or comes, without the key.
            | Self::KeyNotSent
            | Self::KeyNotSentWithoutText => NoticeLevel::Warning,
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
            Self::WordListCheckFailed => &strings.word_list_check_failed_title,
            Self::ServerNeededForDictation => &strings.server_needed_for_dictation_title,
            Self::ModelNoLongerSupported => &strings.model_no_longer_supported_title,
            Self::WrongPackage => &strings.wrong_package_title,
            Self::PackageReplaced => &strings.package_replaced_title,
            Self::PackageReplacedNoRestart => &strings.package_replaced_no_restart_title,
            Self::KeyNotSent => &strings.key_not_sent_title,
            Self::KeyNotSentWithoutText => &strings.key_not_sent_without_text_title,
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
    /// DanyWhere: whether the person can put it right or it is the app's
    /// fault ([`NoticeCode::cause`]), made with the notice, its detail and
    /// its origin.
    pub cause: NoticeCause,
    /// DanyWhere: where the failure came from, where its code leaves that
    /// open; the window gets only [`Self::cause`].
    #[serde(skip)]
    pub origin: Option<NoticeOrigin>,
}

impl Notice {
    pub fn new(code: NoticeCode, source: NoticeSource) -> Self {
        Self {
            code,
            level: code.level(),
            source,
            detail: None,
            cause: code.cause(None, None),
            origin: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<Option<String>>) -> Self {
        self.detail = detail.into();
        self.cause = self.code.cause(self.detail.as_deref(), self.origin);
        self
    }

    /// DanyWhere: where the failure came from ([`NoticeOrigin`]), which
    /// sorts a code several failures share.
    pub fn with_origin(mut self, origin: impl Into<Option<NoticeOrigin>>) -> Self {
        self.origin = origin.into();
        self.cause = self.code.cause(self.detail.as_deref(), self.origin);
        self
    }
}

enum_with_all! {
/// DanyWhere: a fault of the app that only the window sees: a command that
/// failed or broke off where nothing the person did or can do explains it,
/// as opposed to a refusal that says why (a key another shortcut has, a
/// file that isn't audio, a network that is away). Every message of the
/// window says whose fault it is (`notify`'s `cause` in
/// `src/stores/noticeStore.ts`, which doesn't compile without it), and
/// one of the app's names its fault here, so a report can name it; never
/// its detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum WindowFault {
    /// The settings, a profile, a shortcut's list, the keyboard library,
    /// a provider's sign-in or a prompt weren't changed, and the backend
    /// gave no reason the person can act on, or the command broke off.
    SettingsNotChanged,
    /// A History entry's version wasn't saved, moved or deleted, or the
    /// entry wasn't deleted.
    HistoryNotChanged,
    /// The collected pieces weren't changed.
    PiecesNotChanged,
    /// The permissions (macOS) couldn't be read or asked for.
    PermissionsNotAsked,
    /// DanyWhere's input method (macOS) couldn't be set up.
    InputMethodNotSetUp,
    /// A key field couldn't start listening, other than for Secure Input.
    KeyFieldNotListening,
    /// The dialog to choose a file to transcribe broke off.
    FileNotPicked,
}
}

/// DanyWhere: why the shortcuts didn't do what the window asked of them (a
/// key field that was to listen, a change of the keyboard library), as far
/// as that decides whose it is: the window shows `message` and offers to
/// report only what [`cause`](Self::cause) names the app's
/// (`useShortcutCapture.ts`, `KeyboardImplementationSelector.tsx`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ShortcutsFailure {
    pub kind: ShortcutsFailureKind,
    /// What failed, in English, as the window showed it before.
    pub message: String,
    /// Whose it is, by its kind ([`ShortcutsFailureKind::cause`]).
    pub cause: NoticeCause,
}

/// What kind of failure a [`ShortcutsFailure`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutsFailureKind {
    /// The shortcuts' thread didn't answer in time; trying again helps.
    NotInTime,
    /// The keyboard library may not read the keyboard: Accessibility or
    /// Input Monitoring on macOS, the input devices (`/dev/input`,
    /// `/dev/uinput`) on Linux, which the person grants.
    NoKeyboardAccess,
    /// macOS Secure Input holds the keys (`secure_input`).
    SecureInput,
    /// Anything else, which nothing the person did explains.
    Other,
}

impl ShortcutsFailureKind {
    /// Whose a failure of this kind is: the person's where they can grant,
    /// wait or try again, else the app's.
    pub fn cause(self) -> NoticeCause {
        match self {
            Self::NotInTime | Self::NoKeyboardAccess | Self::SecureInput => NoticeCause::Person,
            Self::Other => NoticeCause::App,
        }
    }
}

impl ShortcutsFailure {
    pub fn new(kind: ShortcutsFailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            cause: kind.cause(),
        }
    }
}

impl From<String> for ShortcutsFailure {
    fn from(message: String) -> Self {
        Self::new(ShortcutsFailureKind::Other, message)
    }
}

impl From<&str> for ShortcutsFailure {
    fn from(message: &str) -> Self {
        Self::new(ShortcutsFailureKind::Other, message)
    }
}

impl std::fmt::Display for ShortcutsFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// DanyWhere: what a report is asked for from a message's panel: a
/// notice by its code and source, or a fault only the window saw. What the
/// window hands back can't carry a detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NoticeAsked {
    Notice {
        code: NoticeCode,
        source: NoticeSource,
    },
    Window {
        fault: WindowFault,
    },
}

/// The active notices, newest first, and, for a problem report, the code
/// and source of the last error and the last warning raised, kept in memory
/// only.
#[derive(Default)]
pub struct NoticeStore(Mutex<Vec<Notice>>, Mutex<KeptForReport>);

/// The last error and warning raised, by code and source, and the cause
/// each code and source was raised with last since the start: a report may
/// be asked for one only where that was the app's ([`for_report_asked`]).
#[derive(Default, Clone)]
struct KeptForReport {
    error: Option<(NoticeCode, NoticeSource)>,
    warning: Option<(NoticeCode, NoticeSource)>,
    last_causes: Vec<((NoticeCode, NoticeSource), NoticeCause)>,
}

impl NoticeStore {
    fn lock(&self) -> MutexGuard<'_, Vec<Notice>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kept(&self) -> KeptForReport {
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn keep_for_report(&self, notice: &Notice) {
        if notice.code == NoticeCode::UpdateAvailable {
            return;
        }
        let mut kept = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let at = (notice.code, notice.source);
        match kept
            .last_causes
            .iter_mut()
            .find(|(kept_at, _)| *kept_at == at)
        {
            Some((_, cause)) => *cause = notice.cause,
            None => kept.last_causes.push((at, notice.cause)),
        }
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
        if active
            .iter()
            .any(|old| old.source == notice.source && old.code == notice.code)
        {
            self.keep_for_report(&notice);
        }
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

/// DanyWhere: the notice a report names: the one asked for from its panel,
/// by its code and source, whatever came since, where this run raised that
/// code and source last as a fault of the app (a panel left open from an
/// earlier raising of the person's names nothing it wasn't); else, and
/// without one asked, [`for_report`]'s.
/// A fault only the window saw names no notice ([`window_fault_asked`]).
/// Never a detail.
pub fn for_report_asked(store: &NoticeStore, asked: Option<NoticeAsked>) -> Option<Notice> {
    match asked {
        Some(NoticeAsked::Notice { code, source })
            if store
                .kept()
                .last_causes
                .contains(&((code, source), NoticeCause::App)) =>
        {
            let mut notice = Notice::new(code, source);
            notice.cause = NoticeCause::App;
            Some(notice)
        }
        Some(NoticeAsked::Window { .. }) => None,
        Some(NoticeAsked::Notice { .. }) | None => for_report(store),
    }
}

/// DanyWhere: the fault only the window saw that a report was asked for
/// from its message, which the report names in the place of a notice.
pub fn window_fault_asked(asked: Option<NoticeAsked>) -> Option<WindowFault> {
    match asked {
        Some(NoticeAsked::Window { fault }) => Some(fault),
        Some(NoticeAsked::Notice { .. }) | None => None,
    }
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

    // DanyWhere: the sorting of every notice, as the summary of the card
    // that made it names it. The match is exhaustive, so a new code doesn't
    // build without its row here either.
    fn expected_cause(
        code: NoticeCode,
        detail: Option<&str>,
        origin: Option<NoticeOrigin>,
    ) -> NoticeCause {
        use NoticeCause::{App, Person};
        // The speech helper's failures, by the id the detail carries:
        // memory, a damaged file and a computer that runs no models the
        // person can do something about; any other or a raw error not.
        let by_speech_failure = |detail: Option<&str>| match detail {
            Some("too_little_memory" | "file_damaged" | "not_this_computer") => Person,
            _ => App,
        };
        match code {
            NoticeCode::WordListCheckFailed => match detail {
                Some("unreadable") => App,
                _ => Person,
            },
            NoticeCode::TranscriptionFailed
            | NoticeCode::ModelLoadFailed
            | NoticeCode::FileTranscriptionFailed
            | NoticeCode::InstructionTranscriptionFailed => match origin {
                // A model without files here, or one that went: theirs to
                // download or choose, whatever the detail says.
                Some(NoticeOrigin::ModelMissing) => Person,
                _ => by_speech_failure(detail),
            },
            // Ours only where our own steps or our own keys broke.
            NoticeCode::PasteFailed => match origin {
                Some(NoticeOrigin::EndSteps | NoticeOrigin::KeysInside) => App,
                _ => Person,
            },
            // Ours only where our own recorder failed.
            NoticeCode::RecordingFailed => match origin {
                Some(NoticeOrigin::Recorder) => App,
                _ => Person,
            },
            // Theirs only where the microphone failed.
            NoticeCode::RecordingInterrupted => match origin {
                Some(NoticeOrigin::Microphone) => Person,
                _ => App,
            },
            NoticeCode::PasteBlockedElevated
            | NoticeCode::NoMicrophone
            | NoticeCode::MicrophoneSilent
            | NoticeCode::MicPermissionDenied
            | NoticeCode::NoModelSelected
            | NoticeCode::PostProcessFailed
            | NoticeCode::FilePostProcessFailed
            | NoticeCode::HistoryPostProcessFailed
            | NoticeCode::AppMissedShortcut
            | NoticeCode::OutdatedPrompts
            | NoticeCode::PostProcessEffortRefused
            | NoticeCode::RestartAppForInputMethod
            | NoticeCode::InstructionGaveNoText
            | NoticeCode::UpdateAvailable
            | NoticeCode::HistoryUnavailable
            | NoticeCode::RestartingForUpdate
            | NoticeCode::PackageReplaced
            | NoticeCode::RecordingCutShort
            | NoticeCode::ServerDidNotTranscribe
            | NoticeCode::ServerDidNotPostProcess
            | NoticeCode::ServerNeededForDictation
            | NoticeCode::ModelNoLongerSupported
            | NoticeCode::WrongPackage
            | NoticeCode::KeyNotSent
            | NoticeCode::KeyNotSentWithoutText => Person,
            NoticeCode::SettingsRestored
            | NoticeCode::SettingsReset
            | NoticeCode::SettingsNotSaved
            | NoticeCode::HistorySetAside
            | NoticeCode::DictationInterrupted
            | NoticeCode::HistoryNotSaved
            | NoticeCode::RecordingNotSaved
            | NoticeCode::PackageReplacedNoRestart => App,
        }
    }

    const ORIGINS: [Option<NoticeOrigin>; 6] = [
        None,
        Some(NoticeOrigin::Microphone),
        Some(NoticeOrigin::Recorder),
        Some(NoticeOrigin::EndSteps),
        Some(NoticeOrigin::KeysInside),
        Some(NoticeOrigin::ModelMissing),
    ];

    #[test]
    fn every_notice_is_sorted_as_the_table_says() {
        let details = [
            None,
            Some("too_little_memory"),
            Some("file_damaged"),
            Some("not_this_computer"),
            Some("helper_missing"),
            Some("speech_failed"),
            Some("Parakeet: the helper ended (exit status 139)"),
            Some("/home/erika/models/file_damaged.gguf"),
            Some("Model not downloaded"),
            Some("Model not found: whisper-large-v3-turbo"),
        ];
        let mut wrong = Vec::new();
        for &code in NoticeCode::ALL {
            for detail in details {
                for origin in ORIGINS {
                    let expected = expected_cause(code, detail, origin);
                    // Either order of detail and origin sorts alike.
                    let notice = Notice::new(code, NoticeSource::Dictation)
                        .with_detail(detail.map(str::to_string))
                        .with_origin(origin);
                    let other_way = Notice::new(code, NoticeSource::Dictation)
                        .with_origin(origin)
                        .with_detail(detail.map(str::to_string));
                    if code.cause(detail, origin) != expected
                        || notice.cause != expected
                        || other_way.cause != expected
                    {
                        wrong.push(format!(
                            "{code:?} with {detail:?} from {origin:?}: {:?}",
                            notice.cause
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "sorted otherwise: {wrong:#?}");
    }

    // A Bluetooth headset gone during the dictation is the person's to look
    // at, as the notice says ("Check the microphone"); a recording that
    // couldn't be stopped, or whose audio processing panicked, is ours.
    #[test]
    fn a_recording_broken_off_by_its_microphone_is_theirs_by_our_recorder_ours() {
        let interrupted = |origin| {
            dictation(NoticeCode::RecordingInterrupted)
                .with_origin(origin)
                .cause
        };
        assert_eq!(
            interrupted(Some(NoticeOrigin::Microphone)),
            NoticeCause::Person
        );
        assert_eq!(interrupted(Some(NoticeOrigin::Recorder)), NoticeCause::App);
        assert_eq!(interrupted(None), NoticeCause::App);
    }

    // A microphone that didn't start: a device that is busy, gone or
    // refuses is the person's; our own recorder's failure is ours.
    #[test]
    fn a_microphone_that_didn_t_start_is_ours_only_where_our_recorder_failed() {
        let failed = |origin| {
            dictation(NoticeCode::RecordingFailed)
                .with_detail(Some("Device busy: hw:1,0".to_string()))
                .with_origin(origin)
                .cause
        };
        assert_eq!(failed(Some(NoticeOrigin::Microphone)), NoticeCause::Person);
        assert_eq!(failed(Some(NoticeOrigin::Recorder)), NoticeCause::App);
    }

    // A paste that failed: Accessibility, a typing tool, the field are the
    // person's; the end's steps this version can't run and our own way of
    // pressing keys that broke are ours, by the kind of the error, not its
    // words.
    #[test]
    fn a_paste_that_failed_is_ours_only_where_our_own_steps_or_keys_broke() {
        use crate::insertion::InsertError;
        let failed = |origin| dictation(NoticeCode::PasteFailed).with_origin(origin).cause;
        assert_eq!(failed(None), NoticeCause::Person);
        assert_eq!(failed(Some(NoticeOrigin::EndSteps)), NoticeCause::App);
        assert_eq!(failed(Some(NoticeOrigin::KeysInside)), NoticeCause::App);

        let theirs = InsertError::from("Enigo state not initialized".to_string());
        assert_eq!(theirs.origin(), None);
        let ours = InsertError::ours("Main thread dropped the input request");
        assert_eq!(ours.origin(), Some(NoticeOrigin::KeysInside));
        assert_eq!(
            ours.clone()
                .context("a step before the text failed")
                .origin(),
            Some(NoticeOrigin::KeysInside),
            "wrapped, it stays ours"
        );
        // Whatever the words say: only the kind counts.
        assert_eq!(
            InsertError::from(format!("inside DanyWhere: {}", ours.message)).origin(),
            None
        );
    }

    // Ways tried one after the other (wtype, dotool, ydotool, then Enigo on
    // Linux): a way that failed for a reason of the person's (a tool
    // missing or refused) keeps the whole failure theirs, even where the
    // last way then broke inside DanyWhere.
    #[test]
    fn ways_that_all_failed_are_ours_only_where_each_broke_inside() {
        use crate::insertion::InsertError;
        let of = |failed: &[bool]| InsertError::of_ways("no way sent the key press", failed).ours;
        assert!(of(&[true]), "Enigo alone, broken inside");
        assert!(of(&[true, true]));
        assert!(!of(&[false, true]), "wtype refused, then Enigo broke");
        assert!(!of(&[true, false]));
        assert!(!of(&[false]));
        assert!(!of(&[]), "no way at all");
    }

    // The window may ask a report only for a notice whose last raising was
    // a fault of the app: a code it never raised, or raised as the
    // person's ("Update available", a paste refused by the field), names
    // the report's own choice instead, which here is another notice, so
    // the answer tells the two apart.
    #[test]
    fn a_report_names_only_a_notice_raised_as_a_fault_of_the_app() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        store.raise(&sink, dictation(NoticeCode::PasteFailed));
        store.raise(
            &sink,
            Notice::new(NoticeCode::SettingsReset, NoticeSource::SettingsFile),
        );
        let asked =
            |code, source| for_report_asked(&store, Some(NoticeAsked::Notice { code, source }));
        let own_choice = for_report(&store);
        assert_eq!(
            own_choice.as_ref().map(|notice| notice.code),
            Some(NoticeCode::SettingsReset)
        );
        assert_eq!(
            asked(NoticeCode::UpdateAvailable, NoticeSource::Update),
            own_choice
        );
        assert_eq!(
            asked(NoticeCode::PasteFailed, NoticeSource::Dictation),
            own_choice,
            "raised as the person's: not named"
        );
        assert_eq!(
            asked(NoticeCode::HistorySetAside, NoticeSource::History),
            own_choice,
            "never raised: not named"
        );
        // Raised as ours, it is named, sorted as ours.
        store.raise(
            &sink,
            dictation(NoticeCode::PasteFailed).with_origin(NoticeOrigin::EndSteps),
        );
        let named = asked(NoticeCode::PasteFailed, NoticeSource::Dictation);
        assert_eq!(
            named.as_ref().map(|notice| notice.code),
            Some(NoticeCode::PasteFailed)
        );
        assert_eq!(named.map(|notice| notice.cause), Some(NoticeCause::App));
        // A fault only the window saw names no notice.
        let window = Some(NoticeAsked::Window {
            fault: WindowFault::SettingsNotChanged,
        });
        assert_eq!(for_report_asked(&store, window), None);
        assert_eq!(
            window_fault_asked(window),
            Some(WindowFault::SettingsNotChanged)
        );
    }

    // What counts is how the code and source were raised last: once ours,
    // then the person's in the same slot, a report asked for it names the
    // report's own choice, never the old fault as ours; raised as ours
    // again, it is named again.
    #[test]
    fn a_report_goes_by_the_last_raising_of_its_code_and_source() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        let speech =
            |id: &str| dictation(NoticeCode::TranscriptionFailed).with_detail(Some(id.to_string()));
        let asked = || {
            for_report_asked(
                &store,
                Some(NoticeAsked::Notice {
                    code: NoticeCode::TranscriptionFailed,
                    source: NoticeSource::Dictation,
                }),
            )
        };
        store.raise(&sink, speech("helper_missing"));
        assert_eq!(asked().map(|notice| notice.cause), Some(NoticeCause::App));

        store.raise(&sink, speech("too_little_memory"));
        assert_eq!(active(&store)[0].cause, NoticeCause::Person);
        store.raise(
            &sink,
            Notice::new(NoticeCode::SettingsNotSaved, NoticeSource::SettingsSave),
        );
        assert_eq!(
            asked().map(|notice| notice.code),
            Some(NoticeCode::SettingsNotSaved),
            "the report's own choice, not the fault of before"
        );

        // Also after the notice ended: its last raising counts.
        store.clear(&sink, NoticeSource::Dictation, None);
        assert_eq!(
            asked().map(|notice| notice.code),
            Some(NoticeCode::SettingsNotSaved)
        );

        store.raise(&sink, speech("speech_failed"));
        assert_eq!(
            asked().map(|notice| (notice.code, notice.cause)),
            Some((NoticeCode::TranscriptionFailed, NoticeCause::App))
        );
    }

    // A model without files here or one that went ("Model not downloaded",
    // "Model not found: …") is the person's to download or choose: the
    // transcription says so by the kind of its error, whatever words the
    // detail carries.
    #[test]
    fn a_missing_model_is_the_person_s_by_its_kind_not_its_words() {
        use crate::speech_failure::{notice_origin, ModelMissing};
        for code in [
            NoticeCode::TranscriptionFailed,
            NoticeCode::ModelLoadFailed,
            NoticeCode::FileTranscriptionFailed,
            NoticeCode::InstructionTranscriptionFailed,
        ] {
            let error = anyhow::Error::new(ModelMissing("Model not downloaded".to_string()))
                .context("Failed to load the model");
            let origin = notice_origin(&error);
            assert_eq!(origin, Some(NoticeOrigin::ModelMissing), "{code:?}");
            let notice = Notice::new(code, NoticeSource::File)
                .with_detail(Some(error.to_string()))
                .with_origin(origin);
            assert_eq!(notice.cause, NoticeCause::Person, "{code:?}");
        }
        // Another error with the same words is no missing model.
        let lookalike = anyhow::anyhow!("Model not downloaded");
        assert_eq!(notice_origin(&lookalike), None);
        assert_eq!(
            NoticeCode::FileTranscriptionFailed.cause(Some("Model not downloaded"), None),
            NoticeCause::App
        );
    }

    #[test]
    fn every_code_is_listed_once() {
        let names: std::collections::BTreeSet<String> = NoticeCode::ALL
            .iter()
            .map(|code| format!("{code:?}"))
            .collect();
        assert_eq!(names.len(), NoticeCode::ALL.len());
    }

    #[test]
    fn a_speech_failure_of_the_person_s_computer_is_theirs_and_none_of_them_ours() {
        use crate::speech_failure::SpeechFailure;
        for failure in SpeechFailure::ALL {
            let expected = match failure {
                SpeechFailure::TooLittleMemory
                | SpeechFailure::FileDamaged
                | SpeechFailure::NotThisComputer => NoticeCause::Person,
                SpeechFailure::HelperMissing | SpeechFailure::Other => NoticeCause::App,
            };
            assert_eq!(
                NoticeCode::TranscriptionFailed.cause(Some(failure.id()), None),
                expected,
                "{failure:?}"
            );
        }
        // The detail only says where the code leaves it open.
        assert_eq!(
            NoticeCode::NoMicrophone.cause(Some("speech_failed"), None),
            NoticeCause::Person
        );
        assert_eq!(
            NoticeCode::SettingsReset.cause(Some("too_little_memory"), None),
            NoticeCause::App
        );
    }

    // A report asked for from a notice's panel names that notice, also when
    // a newer error came meanwhile, and never its detail.
    #[test]
    fn the_report_asked_from_a_notice_names_exactly_that_notice() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        let asked = Notice::new(NoticeCode::HistorySetAside, NoticeSource::History).with_detail(
            Some("/home/erika/History moved aside (Erika Mustermann)".to_string()),
        );
        store.raise(&sink, asked.clone());
        store.raise(
            &sink,
            dictation(NoticeCode::DictationInterrupted).with_detail(Some("10.0.0.7".to_string())),
        );
        let named = for_report_asked(
            &store,
            Some(NoticeAsked::Notice {
                code: asked.code,
                source: asked.source,
            }),
        );
        assert_eq!(
            named,
            Some(Notice::new(
                NoticeCode::HistorySetAside,
                NoticeSource::History
            ))
        );
        assert_eq!(named.and_then(|notice| notice.detail), None);

        // Also once it ended.
        store.clear(&sink, NoticeSource::History, None);
        assert_eq!(
            for_report_asked(
                &store,
                Some(NoticeAsked::Notice {
                    code: NoticeCode::HistorySetAside,
                    source: NoticeSource::History,
                }),
            ),
            Some(Notice::new(
                NoticeCode::HistorySetAside,
                NoticeSource::History
            ))
        );

        // Without one asked, the report's own choice.
        assert_eq!(
            for_report_asked(&store, None),
            Some(dictation(NoticeCode::DictationInterrupted))
        );
    }

    // The same fault again and again stays one notice of its source, sorted
    // alike each time: nothing counts it and nothing else is raised.
    #[test]
    fn the_same_fault_again_is_one_notice_sorted_alike() {
        let (store, sink) = (NoticeStore::default(), RecordingSink::default());
        let fault = dictation(NoticeCode::TranscriptionFailed)
            .with_detail(Some("speech_failed".to_string()));
        for _ in 0..3 {
            store.raise(&sink, fault.clone());
        }
        assert_eq!(active(&store), vec![fault.clone()]);
        assert_eq!(fault.cause, NoticeCause::App);
        let events = sink.take();
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|event| *event
            == CoreEvent::NoticesChanged {
                notices: vec![fault.clone()],
                raised: Some(fault.clone()),
            }));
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

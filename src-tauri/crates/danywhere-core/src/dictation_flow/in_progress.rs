//! DanyWhere: a dictation between the end of its recording and its History
//! entry. The entry is saved only once the dictation is transcribed and
//! post-processed (`super::finish_transcribed`); until then two things say
//! what is known of it:
//!
//! - on disk, the [`DictationNote`] beside its recording
//!   (`ports::History::keep_note`): its text once there is one, whether
//!   post-processing was asked for, its profile and end, its window once
//!   taken and its spoken instruction once heard. A quit, a crash or an
//!   update's restart before the entry leaves it for the next start, which
//!   makes the recording's entry from it
//!   (`HistoryManager::keep_recordings_without_entry`). Once the entry is
//!   made it goes into it as a whole ([`DictationNote::unsaved`]), before
//!   its text goes in and before it is saved (`super::saving`), and the
//!   next start saves that one. The note goes when the entry is saved and
//!   when the dictation is cancelled.
//! - in memory, the [`DictationInProgress`] the flow tells through the port
//!   `ports::InProgress`: History's page shows it as its newest row until
//!   the entry takes its place. The app keeps the last one told in an
//!   [`InProgressBoard`] for a page that opens later.
//!
//! Neither is a row of History's database, so nothing that reads History
//! (the search, "Paste Last Transcript", the context of earlier dictations,
//! the storage limit) ever meets a dictation that isn't finished.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::collected_context::ContextPiece;
use crate::dictation_context::{CapturedApp, FrontCapture};
use crate::dictation_record::DictationRecord;
use crate::dictation_snapshot::DictationSnapshot;
use crate::history_entry::{EntryTextPieces, HistoryEntry};

/// What is known of a dictation whose entry isn't saved yet, as the note
/// beside its recording keeps it (JSON, named fields). Every field may be
/// missing from a note that is read: it counts as not known.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DictationNote {
    /// What was recognized, once it was, as the entry would keep it;
    /// `None` before, and when nothing was heard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Post-processing was asked for (`DictationSnapshot::post_process`).
    #[serde(default)]
    pub post_process_requested: bool,
    /// Its profile and its end (`DictationRecord::of_dictation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<DictationRecord>,
    /// The window it was dictated in, once the flow took it; never an
    /// application the settings exclude (`FrontCapture::Excluded`), as for
    /// the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<NoteWindow>,
    /// The spoken instruction as heard, once it was; `None` without one, or
    /// when it was heard as nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
    /// Whether a server for speech was in use when the recording ended,
    /// so that its audio may have gone there (for its text, for the words
    /// shown while it ran, or in pieces while it was spoken); `None` in a
    /// note from before this was kept, which can't tell. An entry made from
    /// the note says so in History's line "Sent" (`failed_request`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_in_use: Option<bool>,
    /// No transcription of its recording has ended: from the recording's end
    /// until then, for good where nothing was said in it and it goes to no
    /// model. The entry made from the note keeps it
    /// (`DictationRecord::not_transcribed`); not so in a note from before
    /// this was kept, which can't tell.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_transcribed: bool,
    /// The word lists' check's request, from before it went out (it may
    /// have reached its provider) and as it ended
    /// (`word_list_check::request_kept`); `None` without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_check: Option<crate::failed_request::FailedRequest>,
    /// The entry as it is to be saved, from before it is until it was: with
    /// its post-processed version and the prompt's name, its language and
    /// its speech model, its window and context, and how its text went in,
    /// which the fields above don't know. It stays where History couldn't
    /// save it. `None` before that, and where it can't be read (another
    /// version's form of an entry), which leaves the rest of the note.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_or_none"
    )]
    pub unsaved: Option<Box<HistoryEntry>>,
    /// The collected context's pieces that went along with it, which
    /// History keeps beside the entry ([`Self::unsaved`]).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "known_or_none"
    )]
    pub pieces: Vec<ContextPiece>,
    /// The text pieces that went in with what was spoken, kept the same
    /// way.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_or_none"
    )]
    pub text_pieces: Option<EntryTextPieces>,
}

/// Whether `settings` use a server for speech.
fn server_in_use(settings: &crate::settings::AppSettings) -> bool {
    crate::speech_server::server_in_use(settings).is_some()
        || crate::sharplight_server::sharplight_in_use(settings).is_some()
}

/// A value in the form this version knows, else none.
fn known_or_none<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    note: D,
) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(note)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The window a dictation ended in, as its note keeps it: the fields of
/// [`CapturedApp`], which History's entry stores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteWindow {
    pub app_id: String,
    pub app_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl From<&CapturedApp> for NoteWindow {
    fn from(app: &CapturedApp) -> Self {
        Self {
            app_id: app.app_id.clone(),
            app_name: app.app_name.clone(),
            title: app.title.clone(),
        }
    }
}

impl From<&NoteWindow> for CapturedApp {
    fn from(window: &NoteWindow) -> Self {
        Self {
            app_id: window.app_id.clone(),
            app_name: window.app_name.clone(),
            title: window.title.clone(),
        }
    }
}

impl DictationNote {
    /// What is known when the recording of the dictation `snapshot` ends:
    /// whether it post-processes, its profile and its end, and that it isn't
    /// transcribed yet.
    pub fn of_dictation(snapshot: &DictationSnapshot) -> Self {
        Self {
            text: None,
            post_process_requested: snapshot.post_process,
            record: Some(DictationRecord::of_recorded_end(
                &snapshot.settings.profiles,
                &snapshot.profile_id,
                snapshot.recorded_end(),
                None,
                None,
            )),
            window: None,
            instruction: None,
            server_in_use: Some(server_in_use(&snapshot.settings)),
            not_transcribed: true,
            ..Self::default()
        }
    }

    /// DanyWhere: what is known of a recording the app's end cut short
    /// (`dictation_flow::at_exit`), with the stored `settings`: whether a
    /// server may have heard it, and that nothing transcribed it. No end was chosen, so nothing says that
    /// post-processing was asked for.
    pub fn of_cut_short(settings: &crate::settings::AppSettings) -> Self {
        Self {
            server_in_use: Some(server_in_use(settings)),
            not_transcribed: true,
            ..Self::default()
        }
    }

    /// With the recognized `text`; one that is only blanks is none.
    pub fn with_text(mut self, text: &str) -> Self {
        self.text = Some(text.to_string()).filter(|text| !text.trim().is_empty());
        self
    }

    /// With the spoken instruction as heard; one heard as nothing is none.
    pub fn with_instruction(mut self, heard: Option<&str>) -> Self {
        self.instruction = heard
            .map(str::trim)
            .filter(|heard| !heard.is_empty())
            .map(str::to_string);
        self
    }

    /// With the window `captured` names; an excluded application, or none,
    /// leaves it out.
    pub fn with_window(mut self, captured: &FrontCapture) -> Self {
        self.window = captured.app().map(NoteWindow::from);
        self
    }

    /// The window as History's entry stores it.
    pub fn window_app(&self) -> Option<CapturedApp> {
        self.window.as_ref().map(CapturedApp::from)
    }
}

/// How far a dictation in progress is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum InProgressStage {
    /// Its recording is being turned into text.
    Transcribing,
    /// Its text is there and goes through the word list check or
    /// post-processing.
    PostProcessing,
    /// Its text is there, and nothing more runs before its entry is saved.
    Transcribed,
}

/// The dictation in progress, as History's page shows it until its entry
/// takes its place. It holds no window and no application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DictationInProgress {
    /// Its recording's file, which its entry will name.
    pub file_name: String,
    /// When its recording ended (Unix seconds).
    pub recorded_at: i64,
    pub stage: InProgressStage,
    /// What was recognized, once it was; `None` before, and when nothing
    /// was heard.
    pub text: Option<String>,
}

impl DictationInProgress {
    /// The dictation whose recording `file_name` ended at `recorded_at`,
    /// being transcribed.
    pub fn recorded(file_name: &str, recorded_at: i64) -> Self {
        Self {
            file_name: file_name.to_string(),
            recorded_at,
            stage: InProgressStage::Transcribing,
            text: None,
        }
    }

    /// With its text `text` (blanks are none), at `stage`.
    pub fn with_text(&self, text: &str, stage: InProgressStage) -> Self {
        Self {
            stage,
            text: Some(text.to_string()).filter(|text| !text.trim().is_empty()),
            ..self.clone()
        }
    }
}

/// The dictation in progress last told, for a page that opens while it
/// runs; held by the app, one per app.
#[derive(Debug, Default)]
pub struct InProgressBoard(Mutex<Option<DictationInProgress>>);

impl InProgressBoard {
    /// `dictation` is in progress now.
    pub fn show(&self, dictation: &DictationInProgress) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(dictation.clone());
    }

    /// The dictation of recording `file_name` is no longer in progress;
    /// whether it was the one shown. A later dictation's stays.
    pub fn end(&self, file_name: &str) -> bool {
        let mut shown = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if shown
            .as_ref()
            .is_some_and(|dictation| dictation.file_name == file_name)
        {
            *shown = None;
            true
        } else {
            false
        }
    }

    /// The dictation in progress, if one is.
    pub fn current(&self) -> Option<DictationInProgress> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// DanyWhere: shows the dictation whose recording `file_name` ended now on
/// History's page, being transcribed (`in_progress`).
pub(super) fn in_progress_from_now<P: super::ports::InProgress>(
    ports: &P,
    file_name: &str,
) -> DictationInProgress {
    let recorded = DictationInProgress::recorded(file_name, chrono::Utc::now().timestamp());
    ports.show_in_progress(&recorded);
    recorded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(title: Option<&str>) -> CapturedApp {
        CapturedApp {
            app_id: "com.apple.TextEdit".to_string(),
            app_name: "TextEdit".to_string(),
            title: title.map(str::to_string),
        }
    }

    #[test]
    fn a_note_reads_back_as_it_was_written_and_leaves_out_what_isnt_known() {
        let note = DictationNote {
            post_process_requested: true,
            ..DictationNote::default()
        }
        .with_text("hello")
        .with_window(&FrontCapture::App(app(Some("Notes.txt"))))
        .with_instruction(Some(" translate it "));
        let json = serde_json::to_string(&note).expect("write");
        assert_eq!(
            serde_json::from_str::<DictationNote>(&json).expect("read"),
            note
        );
        assert_eq!(note.instruction.as_deref(), Some("translate it"));
        assert_eq!(
            serde_json::to_string(&DictationNote::default()).expect("write"),
            r#"{"post_process_requested":false}"#
        );
        assert_eq!(
            serde_json::from_str::<DictationNote>("{}").expect("read"),
            DictationNote::default()
        );
    }

    #[test]
    fn an_excluded_application_or_none_leaves_no_window_and_blanks_no_text() {
        for captured in [FrontCapture::Excluded, FrontCapture::Nothing] {
            assert_eq!(DictationNote::default().with_window(&captured).window, None);
        }
        let note = DictationNote::default()
            .with_text("  ")
            .with_instruction(Some(""));
        assert_eq!(note, DictationNote::default());
        let window = DictationNote::default()
            .with_window(&FrontCapture::App(app(None)))
            .window_app();
        assert_eq!(window, Some(app(None)));
    }

    #[test]
    fn the_board_ends_only_the_dictation_it_shows() {
        let board = InProgressBoard::default();
        let first = DictationInProgress::recorded("handy-1.opus", 1);
        board.show(&first);
        assert!(!board.end("handy-2.opus"));
        assert_eq!(board.current(), Some(first.clone()));
        let with_text = first.with_text("hello", InProgressStage::PostProcessing);
        board.show(&with_text);
        assert_eq!(
            board.current().map(|shown| (shown.stage, shown.text)),
            Some((InProgressStage::PostProcessing, Some("hello".to_string())))
        );
        assert!(board.end("handy-1.opus"));
        assert_eq!(board.current(), None);
        assert!(!board.end("handy-1.opus"));
    }
}

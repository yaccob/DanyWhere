//! DanyWhere: a dictation into a field of the settings window, for the
//! instruction a post-processing in History runs with (user, 2026-11-29,
//! option b: a microphone button in the field).
//!
//! It is an ordinary dictation with another destination, not a recording of
//! its own: the field's button starts and ends it through the coordinator,
//! as the command line's `--toggle-transcription` does, so the microphone,
//! the speech model, the sounds, the overlay and Escape work as in every
//! dictation. While the field waits ([`waiting`]), the dictation that ends
//! hands its text, as heard, to the field (`dictation_flow`'s
//! `Deliver::deliver_to_field`) and goes nowhere else: no post-processing,
//! no "Append" text, no paste, no History entry and no recording kept. The
//! field hears its answer as a [`FieldDictation`] event, also when nothing
//! came (cancelled, nothing heard, failed), so its button never stays on.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::transcription_coordinator::TranscriptionCoordinator;

/// The field waits for the text of the dictation under way.
static WAITING: AtomicBool = AtomicBool::new(false);

/// What the field hears when its dictation ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct FieldDictation {
    /// The text as heard, trimmed; `None` when nothing came.
    pub text: Option<String>,
}

/// Why a dictation into the field can't start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRefused {
    /// A dictation is under way: the button would end it instead.
    Busy,
}

impl StartRefused {
    pub fn code(self) -> &'static str {
        match self {
            StartRefused::Busy => "busy",
        }
    }
}

/// Whether a dictation into the field may start: not while one is under
/// way, since the coordinator's toggle would end that one instead.
pub fn may_start(dictation_under_way: bool) -> Result<(), StartRefused> {
    if dictation_under_way {
        Err(StartRefused::Busy)
    } else {
        Ok(())
    }
}

/// Whether the field waits for the dictation that ends now.
pub fn waiting() -> bool {
    WAITING.load(Ordering::Acquire)
}

/// Takes the field's wait: `true` once, for whoever answers it.
fn take_wait() -> bool {
    WAITING.swap(false, Ordering::AcqRel)
}

/// Hands the field `text` (`None`: nothing came), when it waits.
pub fn deliver(app: &AppHandle, text: Option<String>) {
    if !take_wait() {
        return;
    }
    let text = text
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    info!(
        "Dictation into the instruction field ended {}",
        if text.is_some() {
            "with text"
        } else {
            "without text"
        }
    );
    if let Err(e) = (FieldDictation { text }).emit(app) {
        warn!("Failed to tell the field about its dictation: {e}");
    }
}

/// A dictation ended without answering the field (cancelled, or it stopped
/// before a recording): the field hears that nothing came.
pub fn end_unanswered(app: &AppHandle) {
    deliver(app, None);
}

/// Starts a dictation whose text goes into the instruction field, with the
/// profile in use, as `--toggle-transcription` starts one. Errors: `busy`
/// while a dictation is under way.
#[tauri::command]
#[specta::specta]
pub fn dictate_into_field(app: AppHandle) -> Result<(), String> {
    may_start(crate::tray::dictation_in_progress(&app)).map_err(|e| e.code().to_string())?;
    if app.try_state::<TranscriptionCoordinator>().is_none() {
        return Err("not ready".to_string());
    }
    WAITING.store(true, Ordering::Release);
    crate::signal_handle::send_transcription_input(&app, false, "instruction field");
    Ok(())
}

/// Ends the field's dictation, which then hands its text to the field. Does
/// nothing when the field doesn't wait.
#[tauri::command]
#[specta::specta]
pub fn stop_field_dictation(app: AppHandle) {
    if waiting() && crate::tray::dictation_in_progress(&app) {
        crate::signal_handle::send_transcription_input(&app, false, "instruction field");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_only_while_no_dictation_is_under_way() {
        assert_eq!(may_start(false), Ok(()));
        assert_eq!(may_start(true), Err(StartRefused::Busy));
        assert_eq!(StartRefused::Busy.code(), "busy");
    }

    #[test]
    fn the_wait_is_answered_once() {
        WAITING.store(true, Ordering::Release);
        assert!(waiting());
        assert!(take_wait());
        assert!(!waiting());
        assert!(!take_wait(), "a second answer finds no wait");
    }
}

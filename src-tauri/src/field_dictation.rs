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
//! field hears its answer as a `field-dictation` event
//! ([`CoreEvent::FieldDictation`]), also when nothing came (cancelled,
//! nothing heard, failed), so its button never stays on.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use tauri::{AppHandle, Manager};

use crate::events::{CoreEvent, EventSink};
use crate::transcription_coordinator::TranscriptionCoordinator;

/// The field waits for the text of the dictation under way.
static WAITING: AtomicBool = AtomicBool::new(false);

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
pub fn deliver(events: &dyn EventSink, text: Option<String>) {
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
    events.send(CoreEvent::FieldDictation { text });
}

/// Whether `started` says yes within `timeout`, asked every `step`.
pub fn wait_for_start(
    started: impl Fn() -> bool,
    timeout: std::time::Duration,
    step: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if started() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(step);
    }
}

/// The field closed: it no longer waits.
pub fn release() {
    WAITING.store(false, Ordering::Release);
}

/// A dictation ended without answering the field (cancelled, or it stopped
/// before a recording): the field hears that nothing came.
pub fn end_unanswered(events: &dyn EventSink) {
    deliver(events, None);
}

/// How long the field's dictation may take to start before the field gives
/// its wait up.
const START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Starts a dictation whose text goes into the instruction field, with the
/// profile in use, as `--toggle-transcription` starts one. Errors: `busy`
/// while a dictation is under way; `not_started` when none started in
/// time, and then the field doesn't wait, so no later dictation goes there.
#[tauri::command]
#[specta::specta]
pub async fn dictate_into_field(app: AppHandle) -> Result<(), String> {
    may_start(crate::tray::dictation_in_progress(&app)).map_err(|e| e.code().to_string())?;
    if app.try_state::<TranscriptionCoordinator>().is_none() {
        return Err("not ready".to_string());
    }
    WAITING.store(true, Ordering::Release);
    crate::signal_handle::send_transcription_input(&app, false, "instruction field");
    let probe = app.clone();
    let started = crate::runtime::spawn_blocking(move || {
        wait_for_start(
            || crate::tray::dictation_in_progress(&probe),
            START_TIMEOUT,
            std::time::Duration::from_millis(50),
        )
    })
    .await
    .unwrap_or(false);
    if !started {
        warn!("The dictation into the instruction field didn't start");
        release();
        return Err("not_started".to_string());
    }
    Ok(())
}

/// The field closed: a dictation that ends later goes its usual way.
#[tauri::command]
#[specta::specta]
pub fn release_field_dictation() {
    release();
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
    use crate::events::testing::RecordingSink;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// The tests that set the field's wait, one at a time: it is global.
    static WAIT: Mutex<()> = Mutex::new(());

    fn hold_wait() -> MutexGuard<'static, ()> {
        WAIT.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[test]
    fn it_starts_only_while_no_dictation_is_under_way() {
        assert_eq!(may_start(false), Ok(()));
        assert_eq!(may_start(true), Err(StartRefused::Busy));
        assert_eq!(StartRefused::Busy.code(), "busy");
    }

    // A wait no dictation answers would swallow the user's next dictation
    // into a field that may be gone: a start that never comes, or a field
    // closed meanwhile, gives the wait up.
    #[test]
    fn a_start_that_never_comes_gives_up_in_time() {
        let polls = std::cell::Cell::new(0);
        let started = wait_for_start(
            || {
                polls.set(polls.get() + 1);
                false
            },
            std::time::Duration::from_millis(30),
            std::time::Duration::from_millis(5),
        );
        assert!(!started);
        assert!(polls.get() >= 2, "asked more than once: {}", polls.get());
        let soon = std::cell::Cell::new(0);
        assert!(wait_for_start(
            || {
                soon.set(soon.get() + 1);
                soon.get() >= 3
            },
            std::time::Duration::from_secs(5),
            std::time::Duration::from_millis(1),
        ));
    }

    #[test]
    fn a_closed_field_gives_its_wait_up() {
        let _wait = hold_wait();
        WAITING.store(true, Ordering::Release);
        release();
        assert!(!waiting());
    }

    #[test]
    fn the_wait_is_answered_once() {
        let _wait = hold_wait();
        WAITING.store(true, Ordering::Release);
        assert!(waiting());
        assert!(take_wait());
        assert!(!waiting());
        assert!(!take_wait(), "a second answer finds no wait");
    }

    #[test]
    fn a_waiting_field_hears_its_trimmed_text_once() {
        let _wait = hold_wait();
        let sink = RecordingSink::default();
        WAITING.store(true, Ordering::Release);
        deliver(&sink, Some("  shorter, please \n".to_string()));
        deliver(&sink, Some("a later dictation".to_string()));
        assert_eq!(
            sink.take(),
            vec![CoreEvent::FieldDictation {
                text: Some("shorter, please".to_string())
            }]
        );
    }

    #[test]
    fn an_empty_dictation_reaches_the_field_as_nothing() {
        let _wait = hold_wait();
        let sink = RecordingSink::default();
        WAITING.store(true, Ordering::Release);
        deliver(&sink, Some("   ".to_string()));
        WAITING.store(true, Ordering::Release);
        end_unanswered(&sink);
        assert_eq!(
            sink.take(),
            vec![
                CoreEvent::FieldDictation { text: None },
                CoreEvent::FieldDictation { text: None },
            ]
        );
    }

    #[test]
    fn a_field_that_does_not_wait_hears_nothing() {
        let _wait = hold_wait();
        let sink = RecordingSink::default();
        WAITING.store(false, Ordering::Release);
        deliver(&sink, Some("text".to_string()));
        end_unanswered(&sink);
        assert!(sink.take().is_empty());
    }
}

//! DanyWhere: a dictation into a field of the settings window, for the
//! instruction a post-processing in History runs with (user, 2026-11-29,
//! option b: a microphone button in the field).
//!
//! It is an ordinary dictation with another destination, not a recording of
//! its own: the field's button starts and ends it through the coordinator,
//! as the command line's `--toggle-transcription` does, so the microphone,
//! the speech model, the sounds, the overlay and Escape work as in every
//! dictation. While the field waits ([`FieldWait::waiting`]), the dictation that ends
//! hands its text, as heard, to the field (`dictation_flow`'s
//! `Deliver::deliver_to_field`) and goes nowhere else: no post-processing,
//! no "Append" text, no paste, no History entry and no recording kept. The
//! field hears its answer as a `field-dictation` event
//! ([`CoreEvent::FieldDictation`]), also when nothing came (cancelled,
//! nothing heard, failed), so its button never stays on.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};

use crate::events::{CoreEvent, EventSink};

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

/// How long the field's dictation may take to start before the field gives
/// its wait up.
const START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether the instruction field waits for the text of the dictation under
/// way. The app's dictation state owns one
/// (`dictation_state::DictationState`); tests make their own.
#[derive(Default)]
pub struct FieldWait(AtomicBool);

impl FieldWait {
    /// Whether the field waits for the dictation that ends now.
    pub fn waiting(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Takes the field's wait: `true` once, for whoever answers it.
    fn take_wait(&self) -> bool {
        self.0.swap(false, Ordering::AcqRel)
    }

    /// Hands the field `text` (`None`: nothing came), when it waits.
    pub fn deliver(&self, events: &dyn EventSink, text: Option<String>) {
        if !self.take_wait() {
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

    /// The field closed: it no longer waits.
    pub fn release(&self) {
        self.0.store(false, Ordering::Release);
    }

    /// A dictation ended without answering the field (cancelled, or it
    /// stopped before a recording): the field hears that nothing came.
    pub fn end_unanswered(&self, events: &dyn EventSink) {
        self.deliver(events, None);
    }

    /// Starts a dictation whose text goes into the instruction field:
    /// `toggle` starts one with the profile in use, as
    /// `--toggle-transcription` does, and `in_progress` tells whether one is
    /// under way. Blocks until it started, at most [`START_TIMEOUT`].
    /// Errors: `busy` while a dictation is under way; `not_started` when
    /// none started in time, and then the field doesn't wait, so no later
    /// dictation goes there.
    pub fn start(
        &self,
        in_progress: impl Fn() -> bool,
        toggle: impl FnOnce(),
    ) -> Result<(), String> {
        self.start_within(in_progress, toggle, START_TIMEOUT)
    }

    /// [`FieldWait::start`] that waits at most `timeout`.
    fn start_within(
        &self,
        in_progress: impl Fn() -> bool,
        toggle: impl FnOnce(),
        timeout: std::time::Duration,
    ) -> Result<(), String> {
        may_start(in_progress()).map_err(|e| e.code().to_string())?;
        self.0.store(true, Ordering::Release);
        toggle();
        if !wait_for_start(in_progress, timeout, std::time::Duration::from_millis(50)) {
            warn!("The dictation into the instruction field didn't start");
            self.release();
            return Err("not_started".to_string());
        }
        Ok(())
    }

    /// Ends the field's dictation (`toggle`), which then hands its text to
    /// the field. Does nothing when the field doesn't wait or no dictation
    /// is under way (`in_progress`).
    pub fn stop(&self, in_progress: bool, toggle: impl FnOnce()) {
        if self.waiting() && in_progress {
            toggle();
        }
    }

    /// Sets the wait, for tests.
    #[cfg(test)]
    fn set_waiting(&self, waiting: bool) {
        self.0.store(waiting, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::testing::RecordingSink;

    #[test]
    fn two_owners_wait_on_their_own() {
        let one = FieldWait::default();
        let other = FieldWait::default();
        let started = AtomicBool::new(false);
        one.start_within(
            || started.load(Ordering::SeqCst),
            || started.store(true, Ordering::SeqCst),
            std::time::Duration::from_secs(1),
        )
        .expect("it starts");
        assert!(one.waiting());
        assert!(!other.waiting(), "the other owner's field doesn't wait");
        one.release();
    }

    // DanyWhere: starting and ending take the app's toggle and question
    // as functions (strand W4b), so the field's rules are tested here.
    #[test]
    fn a_start_while_a_dictation_runs_is_refused_and_starts_nothing() {
        let field = FieldWait::default();
        let toggled = std::cell::Cell::new(false);
        assert_eq!(
            field.start_within(
                || true,
                || toggled.set(true),
                std::time::Duration::from_millis(20)
            ),
            Err("busy".to_string())
        );
        assert!(!toggled.get());
        assert!(!field.waiting());
    }

    #[test]
    fn a_start_that_comes_leaves_the_field_waiting() {
        let field = FieldWait::default();
        let toggled = std::cell::Cell::new(false);
        assert_eq!(
            field.start_within(
                || toggled.get(),
                || toggled.set(true),
                std::time::Duration::from_millis(200)
            ),
            Ok(())
        );
        assert!(toggled.get());
        assert!(field.waiting());
        field.release();
    }

    #[test]
    fn a_start_that_never_comes_is_reported_and_the_field_does_not_wait() {
        let field = FieldWait::default();
        let toggled = std::cell::Cell::new(false);
        assert_eq!(
            field.start_within(
                || false,
                || toggled.set(true),
                std::time::Duration::from_millis(20)
            ),
            Err("not_started".to_string())
        );
        assert!(toggled.get());
        assert!(!field.waiting());
    }

    #[test]
    fn the_field_ends_only_its_own_dictation() {
        let field = FieldWait::default();
        let toggled = std::cell::Cell::new(0);
        field.stop(true, || toggled.set(toggled.get() + 1));
        assert_eq!(toggled.get(), 0, "the field doesn't wait");
        field.set_waiting(true);
        field.stop(false, || toggled.set(toggled.get() + 1));
        assert_eq!(toggled.get(), 0, "no dictation under way");
        field.stop(true, || toggled.set(toggled.get() + 1));
        assert_eq!(toggled.get(), 1);
        field.release();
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
        let field = FieldWait::default();
        field.set_waiting(true);
        field.release();
        assert!(!field.waiting());
    }

    #[test]
    fn the_wait_is_answered_once() {
        let field = FieldWait::default();
        field.set_waiting(true);
        assert!(field.waiting());
        assert!(field.take_wait());
        assert!(!field.waiting());
        assert!(!field.take_wait(), "a second answer finds no wait");
    }

    #[test]
    fn a_waiting_field_hears_its_trimmed_text_once() {
        let field = FieldWait::default();
        let sink = RecordingSink::default();
        field.set_waiting(true);
        field.deliver(&sink, Some("  shorter, please \n".to_string()));
        field.deliver(&sink, Some("a later dictation".to_string()));
        assert_eq!(
            sink.take(),
            vec![CoreEvent::FieldDictation {
                text: Some("shorter, please".to_string())
            }]
        );
    }

    #[test]
    fn an_empty_dictation_reaches_the_field_as_nothing() {
        let field = FieldWait::default();
        let sink = RecordingSink::default();
        field.set_waiting(true);
        field.deliver(&sink, Some("   ".to_string()));
        field.set_waiting(true);
        field.end_unanswered(&sink);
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
        let field = FieldWait::default();
        let sink = RecordingSink::default();
        field.set_waiting(false);
        field.deliver(&sink, Some("text".to_string()));
        field.end_unanswered(&sink);
        assert!(sink.take().is_empty());
    }
}

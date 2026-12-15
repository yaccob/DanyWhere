//! The live overlay once a dictation's text is complete.
//!
//! The end shortcut acts at once: the recording stops, its audio goes to
//! the recognition, the text to post-processing and then in. What showed
//! the words while the recording ran has words left when it ends; the
//! transcription manager shows the recognition's final text as the last
//! live text (`danywhere-transcription`, `transcribe_recording`), and the
//! flow says here when that text is complete
//! (`dictation_flow::ports::Overlay::TextComplete`).
//!
//! A dictation without post-processing is inserted a few milliseconds
//! later, and the overlay used to go with it, before anybody could read
//! the last words. Now it stays [`LINGER`] from the moment the text was
//! complete, then fades as before. Nothing waits for it: the hide is
//! scheduled ([`Surface::hide_overlay_after`]) and the next dictation's
//! overlay, a notice, a cancel or an error take the overlay at once. With
//! post-processing the text has long been there when the dictation ends,
//! and the overlay goes at once, as before.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::delivery::{show_overlay_after, DictationNotice};
use crate::surface::Surface;

/// How long the live text stays after it is complete before the overlay
/// fades: long enough to read the last two or three words, and with the
/// fade's 300 ms still well under a second.
pub const LINGER: Duration = Duration::from_millis(500);

/// The overlay's hide after a dictation whose live text is to stay: when,
/// and which complete text it is for ([`TextOnScreen::due`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Linger {
    /// How much longer the text stays.
    pub delay: Duration,
    turn: u64,
}

#[derive(Default)]
struct Shown {
    /// When the text was complete; `None`: no text is to stay.
    complete: Option<Instant>,
    /// Counts what the overlay showed or hid since.
    turn: u64,
}

/// When the live text of the dictation the overlay shows was complete; the
/// app's dictation state owns one (`dictation_state::DictationState`).
#[derive(Default)]
pub struct TextOnScreen(Mutex<Shown>);

impl TextOnScreen {
    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The live overlay's text was complete `at`.
    pub fn complete(&self, at: Instant) {
        self.shown().complete = Some(at);
    }

    /// The overlay showed something else or hid: the next dictation, a
    /// notice, an error, a cancel. Its text no longer stays, and a hide
    /// scheduled for it is no longer [`due`](Self::due).
    pub fn forget(&self) {
        let mut shown = self.shown();
        shown.complete = None;
        shown.turn = shown.turn.wrapping_add(1);
    }

    /// How much longer, at `now`, the complete text is to stay before the
    /// overlay hides; `None`: nothing to wait for, hide at once. Forgets
    /// the text, so it is asked once per dictation.
    pub fn hide_after(&self, now: Instant) -> Option<Linger> {
        let mut shown = self.shown();
        let complete = shown.complete.take()?;
        let since = now.saturating_duration_since(complete);
        let delay = LINGER.checked_sub(since).filter(|delay| !delay.is_zero())?;
        Some(Linger {
            delay,
            turn: shown.turn,
        })
    }

    /// Whether the hide `linger` scheduled is still to be done: nothing
    /// showed in the overlay and nothing hid it since.
    pub fn due(&self, linger: Linger) -> bool {
        self.shown().turn == linger.turn
    }
}

/// Ends the overlay after a finished dictation: a notice where its text
/// waits takes it at once (`after`, as `delivery::show_overlay_after`);
/// without one the overlay hides, after `linger` when the live text is to
/// stay ([`TextOnScreen::hide_after`]). Returns at once either way.
pub fn close_after_dictation(
    surface: &dyn Surface,
    after: Option<(DictationNotice, Duration)>,
    linger: Option<Linger>,
    ready_keys: impl FnOnce() -> Option<String>,
) {
    match (after, linger) {
        (None, Some(linger)) => surface.hide_overlay_after(linger),
        (after, _) => show_overlay_after(surface, after, ready_keys),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::testing::{RecordingSurface, SurfaceCall};

    /// A text complete at a moment of the test's own, never read from a
    /// clock of the machine's: no test here depends on its speed.
    fn complete_at() -> (TextOnScreen, Instant) {
        let text = TextOnScreen::default();
        let complete = Instant::now();
        text.complete(complete);
        (text, complete)
    }

    fn delay(linger: Option<Linger>) -> Option<Duration> {
        linger.map(|linger| linger.delay)
    }

    #[test]
    fn a_text_just_complete_stays_the_rest_of_the_moment() {
        let (text, complete) = complete_at();
        assert_eq!(
            delay(text.hide_after(complete + Duration::from_millis(120))),
            Some(LINGER - Duration::from_millis(120))
        );
    }

    #[test]
    fn a_text_complete_long_ago_stays_no_longer() {
        // Post-processing took longer than the moment: the overlay goes at
        // once, as before.
        for since in [LINGER, LINGER + Duration::from_secs(3)] {
            let (text, complete) = complete_at();
            assert_eq!(text.hide_after(complete + since), None, "{since:?}");
        }
    }

    #[test]
    fn a_text_complete_later_than_now_stays_the_whole_moment() {
        // A clock read on another thread can be a little ahead.
        let text = TextOnScreen::default();
        let now = Instant::now();
        text.complete(now + Duration::from_millis(5));
        assert_eq!(delay(text.hide_after(now)), Some(LINGER));
    }

    #[test]
    fn the_moment_is_well_under_a_second_with_the_fade() {
        assert!(LINGER + Duration::from_millis(300) < Duration::from_secs(1));
        assert!(LINGER >= Duration::from_millis(300), "two or three words");
    }

    #[test]
    fn without_a_complete_text_the_overlay_hides_at_once() {
        // A dictation without live text, or one whose text was empty: the
        // flow says of neither that its text was complete.
        let text = TextOnScreen::default();
        assert_eq!(text.hide_after(Instant::now()), None);
    }

    #[test]
    fn the_moment_is_asked_once_per_dictation() {
        let (text, complete) = complete_at();
        assert_eq!(delay(text.hide_after(complete)), Some(LINGER));
        assert_eq!(
            text.hide_after(complete),
            None,
            "the next dictation's end doesn't wait for this one's text"
        );
    }

    #[test]
    fn the_scheduled_hide_is_due_while_nothing_else_happened() {
        let (text, complete) = complete_at();
        let linger = text.hide_after(complete).expect("the text stays");
        assert!(text.due(linger));
    }

    #[test]
    fn a_second_dictation_right_after_the_end_takes_the_overlay_at_once() {
        // Its overlay shows (`overlay::show_overlay_state_on_main`): the
        // first one's text and its scheduled hide are gone, and the second
        // one's overlay isn't hidden by it.
        let (text, complete) = complete_at();
        let linger = text.hide_after(complete).expect("the text stays");
        text.forget();
        assert!(!text.due(linger));
    }

    #[test]
    fn a_cancel_during_the_moment_hides_at_once_and_the_hide_does_not_follow() {
        // The cancel hides the overlay (`overlay::hide_recording_overlay`),
        // which forgets the text; the scheduled hide is no longer due.
        let (text, complete) = complete_at();
        let linger = text.hide_after(complete).expect("the text stays");
        text.forget();
        assert!(!text.due(linger));
        // A newer dictation's text is another text.
        text.complete(complete + LINGER);
        assert!(!text.due(linger));
    }

    #[test]
    fn an_error_or_a_notice_takes_the_overlay_before_the_text_was_to_go() {
        // Raised after the text was complete, before the dictation's end:
        // the notice shows (and forgets the text), and the end has no text
        // left to stay for.
        let (text, complete) = complete_at();
        text.forget();
        assert_eq!(text.hide_after(complete), None);
    }

    #[test]
    fn after_a_dictation_without_a_notice_the_overlay_hides_after_the_moment() {
        let (text, complete) = complete_at();
        let linger = text.hide_after(complete + Duration::from_millis(179));
        let surface = RecordingSurface::default();
        close_after_dictation(&surface, None, linger, || panic!("no shortcut needed"));
        assert_eq!(
            surface.take(),
            vec![SurfaceCall::HideOverlayAfter(
                linger.expect("the text stays")
            )]
        );
    }

    #[test]
    fn without_a_moment_the_overlay_hides_at_once_as_before() {
        let surface = RecordingSurface::default();
        close_after_dictation(&surface, None, None, || panic!("no shortcut needed"));
        assert_eq!(surface.take(), vec![SurfaceCall::HideOverlay]);
    }

    #[test]
    fn a_notice_where_the_text_waits_takes_the_overlay_at_once() {
        let surface = RecordingSurface::default();
        let duration = Duration::from_secs(4);
        let (text, complete) = complete_at();
        close_after_dictation(
            &surface,
            Some((DictationNotice::OnClipboard, duration)),
            text.hide_after(complete),
            || panic!("no shortcut needed"),
        );
        assert_eq!(surface.take(), vec![SurfaceCall::ClipboardNotice(duration)]);
        text.complete(complete);
        close_after_dictation(
            &surface,
            Some((DictationNotice::ReadyToInsert, duration)),
            text.hide_after(complete),
            || Some("⌃⇧V".to_string()),
        );
        assert_eq!(
            surface.take(),
            vec![SurfaceCall::ReadyNotice(Some("⌃⇧V".to_string()), duration)]
        );
    }
}

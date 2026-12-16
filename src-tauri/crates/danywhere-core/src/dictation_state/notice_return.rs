//! What the overlay shows once a notice on it is over. A notice takes the
//! place of whatever the overlay showed (`overlay::show_overlay_notice`),
//! also of a recording that goes on: the server can't take the dictation
//! that starts, say. When its time is up, or the person closes it, the
//! recording's overlay comes back as it was, the pill or the Live panel,
//! while that recording still runs; else the overlay goes. Whatever showed
//! on the overlay after the notice (the recording's end, a cancel, a newer
//! recording, another notice) keeps it: an old notice's end touches nothing
//! newer.
//!
//! The app tells [`NoticeReturn`] every look the overlay takes and asks it
//! at a notice's end ([`NoticeReturn::notice_over`]); it carries out the
//! answer.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// A recording's overlay, as the overlay showed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingLook {
    /// The recording session it showed.
    pub session: u64,
    /// The Live panel (`streaming`), else the pill (`recording`).
    pub live: bool,
}

/// What the overlay takes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayLook {
    /// A recording's pill or Live panel.
    Recording(RecordingLook),
    /// A notice, in place of what showed before.
    Notice,
    /// Anything else: "Transcribing…", "Processing…", another short
    /// notice, or nothing (hidden).
    Other,
}

/// Which notice ends: the one a show handed its ticket to, when its time
/// is up, or whichever notice shows now, when the person closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeEnd {
    /// The notice's time is up.
    TimeUp(NoticeTicket),
    /// The person closed the notice on the overlay.
    Closed,
}

/// A notice's show, to ask about at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeTicket(u64);

/// The overlay as it is when a notice ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayNow {
    /// The recording session that records now, if one does.
    pub recording: Option<u64>,
    /// Whether the overlay is switched on for the dictation now.
    pub enabled: bool,
}

/// What the overlay does at a notice's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterNotice {
    /// Something newer has the overlay: nothing changes.
    Leave,
    /// The overlay goes.
    Hide,
    /// The recording's overlay comes back, the Live panel or the pill.
    Return { live: bool },
}

#[derive(Debug)]
struct Shown {
    /// Counts the looks, so a notice's ticket names its own show.
    looks: u64,
    now: OverlayLook,
    /// The recording a notice on the overlay now covers.
    covered: Option<RecordingLook>,
}

/// The overlay's looks as far as a notice's end needs them (see the
/// module). One per app, in `DictationState`.
#[derive(Debug)]
pub struct NoticeReturn {
    shown: Mutex<Shown>,
}

impl Default for NoticeReturn {
    fn default() -> Self {
        Self {
            shown: Mutex::new(Shown {
                looks: 0,
                now: OverlayLook::Other,
                covered: None,
            }),
        }
    }
}

impl NoticeReturn {
    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The overlay took on `look`; the ticket of that show, which a notice
    /// keeps for its end.
    pub fn showed(&self, look: OverlayLook) -> NoticeTicket {
        let mut shown = self.shown();
        shown.looks += 1;
        // A notice covers the recording under it, also under the notice
        // it replaces; anything else covers nothing.
        shown.covered = match (look, shown.now) {
            (OverlayLook::Notice, OverlayLook::Recording(recording)) => Some(recording),
            (OverlayLook::Notice, OverlayLook::Notice) => shown.covered,
            _ => None,
        };
        shown.now = look;
        NoticeTicket(shown.looks)
    }

    /// A notice ends as `end` says, with the overlay as `now` says. On
    /// [`AfterNotice::Return`], `give_back` shows the recording's overlay
    /// before anything else may change the overlay, and that look counts
    /// as shown; it must not call [`NoticeReturn::showed`]. On
    /// [`AfterNotice::Hide`] the caller hides the overlay.
    pub fn notice_over(
        &self,
        end: NoticeEnd,
        now: OverlayNow,
        give_back: impl FnOnce(bool),
    ) -> AfterNotice {
        let mut shown = self.shown();
        let its_own = match end {
            NoticeEnd::TimeUp(NoticeTicket(looks)) => looks == shown.looks,
            NoticeEnd::Closed => shown.now == OverlayLook::Notice,
        };
        if !its_own {
            return AfterNotice::Leave;
        }
        match shown.covered {
            // The recording it covered still runs and is still the newest:
            // its overlay comes back, before anything else can show.
            Some(recording) if now.enabled && now.recording == Some(recording.session) => {
                give_back(recording.live);
                shown.looks += 1;
                shown.covered = None;
                shown.now = OverlayLook::Recording(recording);
                AfterNotice::Return {
                    live: recording.live,
                }
            }
            _ => AfterNotice::Hide,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation_state::RecordingSessions;

    /// What the fake overlay shows.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Screen {
        Hidden,
        Pill(u64),
        Live(u64),
        Notice(&'static str),
        Transcribing,
    }

    /// The app as far as the overlay goes: it tells [`NoticeReturn`] each
    /// look and carries out what a notice's end asks, as `overlay.rs` does.
    struct FakeOverlay {
        returns: NoticeReturn,
        sessions: RecordingSessions,
        screen: Mutex<Screen>,
        recording: Mutex<Option<u64>>,
        enabled: Mutex<bool>,
    }

    impl FakeOverlay {
        fn new() -> Self {
            Self {
                returns: NoticeReturn::default(),
                sessions: RecordingSessions::default(),
                screen: Mutex::new(Screen::Hidden),
                recording: Mutex::new(None),
                enabled: Mutex::new(true),
            }
        }

        fn screen(&self) -> Screen {
            *self.screen.lock().unwrap()
        }

        fn show(&self, screen: Screen, look: OverlayLook) -> NoticeTicket {
            *self.screen.lock().unwrap() = screen;
            self.returns.showed(look)
        }

        /// A recording begins and shows its pill or Live panel.
        fn start(&self, live: bool) -> u64 {
            let session = self.sessions.begin();
            *self.recording.lock().unwrap() = Some(session);
            let screen = if live {
                Screen::Live(session)
            } else {
                Screen::Pill(session)
            };
            self.show(
                screen,
                OverlayLook::Recording(RecordingLook { session, live }),
            );
            session
        }

        /// A notice takes the overlay's place.
        fn notice(&self, name: &'static str) -> NoticeTicket {
            self.show(Screen::Notice(name), OverlayLook::Notice)
        }

        /// The recording ends and its dictation works.
        fn end_recording(&self) {
            *self.recording.lock().unwrap() = None;
            self.show(Screen::Transcribing, OverlayLook::Other);
        }

        /// The overlay is hidden.
        fn hide(&self) {
            self.show(Screen::Hidden, OverlayLook::Other);
        }

        /// The person cancels: the recording stops and the overlay goes.
        fn cancel(&self) {
            *self.recording.lock().unwrap() = None;
            self.hide();
        }

        fn over(&self, end: NoticeEnd) -> AfterNotice {
            let now = OverlayNow {
                recording: *self.recording.lock().unwrap(),
                enabled: *self.enabled.lock().unwrap(),
            };
            let session = self.sessions.current();
            let after = self.returns.notice_over(end, now, |live| {
                *self.screen.lock().unwrap() = if live {
                    Screen::Live(session)
                } else {
                    Screen::Pill(session)
                };
            });
            if after == AfterNotice::Hide {
                self.hide();
            }
            after
        }

        /// The notice's time is up.
        fn time_up(&self, ticket: NoticeTicket) -> AfterNotice {
            self.over(NoticeEnd::TimeUp(ticket))
        }

        /// The person closes the notice.
        fn close(&self) -> AfterNotice {
            self.over(NoticeEnd::Closed)
        }
    }

    #[test]
    fn a_notice_at_the_recording_s_start_gives_way_to_the_pill_after_its_time() {
        let app = FakeOverlay::new();
        let session = app.start(false);
        let ticket = app.notice("server not reachable");
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: false });
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    #[test]
    fn a_notice_over_the_live_panel_gives_way_to_it() {
        let app = FakeOverlay::new();
        let session = app.start(true);
        let ticket = app.notice("server not reachable");
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: true });
        assert_eq!(app.screen(), Screen::Live(session));
    }

    #[test]
    fn a_recording_that_ended_meanwhile_stays_as_its_end_left_it() {
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        app.end_recording();
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Transcribing);
    }

    #[test]
    fn a_recording_that_stopped_without_a_look_of_its_own_takes_the_overlay_with_it() {
        // The recorder stopped while the notice showed, and nothing showed
        // since: no pill of a recording that doesn't run.
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        *app.recording.lock().unwrap() = None;
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn a_cancelled_recording_shows_nothing() {
        let app = FakeOverlay::new();
        app.start(true);
        let ticket = app.notice("server not reachable");
        app.cancel();
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Hidden);
        assert_eq!(app.close(), AfterNotice::Leave, "nothing to close");
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn a_newer_recording_keeps_its_own() {
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        app.cancel();
        let newer = app.start(true);
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Live(newer));
    }

    #[test]
    fn a_notice_of_the_older_recording_s_session_never_returns_to_a_newer_one() {
        // The newer recording began without a look of its own (its overlay
        // is off, say): the notice covered the older one, which ended.
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        let newer = app.sessions.begin();
        *app.recording.lock().unwrap() = Some(newer);
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn closing_the_notice_early_brings_the_pill_back() {
        let app = FakeOverlay::new();
        let session = app.start(false);
        let ticket = app.notice("server not reachable");
        assert_eq!(app.close(), AfterNotice::Return { live: false });
        assert_eq!(app.screen(), Screen::Pill(session));
        // Its time, up later, leaves the pill alone.
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    #[test]
    fn another_notice_meanwhile_keeps_the_overlay_until_its_own_time_is_up() {
        let app = FakeOverlay::new();
        let session = app.start(true);
        let first = app.notice("server not reachable");
        let second = app.notice("model failed to load");
        assert_eq!(app.time_up(first), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Notice("model failed to load"));
        assert_eq!(app.time_up(second), AfterNotice::Return { live: true });
        assert_eq!(app.screen(), Screen::Live(session));
    }

    #[test]
    fn the_pill_given_back_is_no_notice_to_close_or_to_give_back_again() {
        let app = FakeOverlay::new();
        let session = app.start(false);
        let ticket = app.notice("server not reachable");
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: false });
        assert_eq!(app.close(), AfterNotice::Leave);
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    #[test]
    fn a_notice_without_a_recording_under_it_hides_the_overlay() {
        let app = FakeOverlay::new();
        app.start(false);
        app.end_recording();
        let ticket = app.notice("paste failed");
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);

        let app = FakeOverlay::new();
        let ticket = app.notice("paste failed");
        assert_eq!(app.close(), AfterNotice::Hide);
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
    }

    #[test]
    fn an_overlay_switched_off_meanwhile_gives_nothing_back() {
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        *app.enabled.lock().unwrap() = false;
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn the_notice_that_follows_a_return_gives_way_to_the_same_recording() {
        let app = FakeOverlay::new();
        let session = app.start(false);
        let first = app.notice("server not reachable");
        app.time_up(first);
        let second = app.notice("model failed to load");
        assert_eq!(app.time_up(second), AfterNotice::Return { live: false });
        assert_eq!(app.screen(), Screen::Pill(session));
    }
}

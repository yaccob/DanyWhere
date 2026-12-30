//! What the overlay shows once a notice on it is over. A notice takes the
//! place of whatever the overlay showed (`overlay::show_overlay_notice`),
//! also of a recording that goes on: the server can't take the dictation
//! that starts, say. When its time is up, or the person closes it, the
//! recording's overlay comes back as it was, the pill or the Live panel,
//! while that recording still runs and shows, by the coordinator's phase:
//! from its start on, before the microphone is open too, never for a key
//! only tapped (a secret recording). A start the coordinator published
//! counts only once it began its own session ([`OverlayNow::of`]): until
//! then the newest session is the dictation's before, which ended, so a
//! start refused before its session says why on the overlay. A Live panel also comes back while its
//! dictation is still at work, since its recording's end shows nothing new
//! on the overlay; it shows that work. Else the overlay goes. Whatever
//! showed on the overlay after the notice (the recording's end in the pill,
//! a cancel, a newer recording, another notice) keeps it: an old notice's
//! end touches nothing newer. While a notice will give the overlay back, a
//! short message (a word list or profile switched) keeps away from it
//! ([`NoticeReturn::holds_overlay`]).
//!
//! The app tells [`NoticeReturn`] every look the overlay takes, a show
//! through [`NoticeReturn::show`], so a hide from another thread comes
//! after it and takes it down, and asks it at a notice's end
//! ([`NoticeReturn::notice_over`]); it carries out the answer.

use super::RecordingSessions;
use crate::transcription_coordinator::{DictationPhase, PhaseBoard};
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
    /// The name of the workflow's state, as long as that applies
    /// (`circle_sign`): it gives way to anything else.
    State,
    /// Anything else: "Transcribing…", "Processing…", another short
    /// notice.
    Other,
    /// "Processing…" of an older dictation than the newest, which has it
    /// only while nothing but a state does ([`NoticeReturn::lend`]).
    Lent,
    /// Nothing: the overlay is hidden.
    Hidden,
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
    /// The recording session current now.
    pub session: u64,
    /// The start that began that session ([`PhaseBoard::start`]).
    pub session_start: u64,
    /// The dictation's phase now, as the coordinator published it.
    pub phase: DictationPhase,
    /// The start that phase belongs to.
    pub start: u64,
    /// Whether the overlay is switched on for the dictation now.
    pub enabled: bool,
}

impl OverlayNow {
    /// The overlay now: the newest of `sessions`, the phase on `board`,
    /// and whether the overlay is on (`enabled`).
    pub fn of(sessions: &RecordingSessions, board: &PhaseBoard, enabled: bool) -> Self {
        let (phase, start) = board.now_in_start();
        let begun = sessions.begun();
        Self {
            session: begun.session,
            session_start: begun.start,
            phase,
            start,
            enabled,
        }
    }

    /// Whether `recording`'s overlay is to show again now: it is the newest
    /// session, the overlay is on, and its recording starts or records
    /// visibly, or, in the Live panel, its dictation is still at work. A
    /// start counts only once it began its own session: until then the
    /// newest session is the dictation's before, which doesn't run.
    fn gives_back(self, recording: RecordingLook) -> bool {
        if !self.enabled || self.session != recording.session {
            return false;
        }
        match self.phase {
            DictationPhase::Starting => self.session_start == self.start,
            DictationPhase::Recording { shown: true, .. } => true,
            DictationPhase::Processing {
                cancelled: false, ..
            } => recording.live,
            DictationPhase::Idle
            | DictationPhase::Recording { shown: false, .. }
            | DictationPhase::Processing {
                cancelled: true, ..
            }
            | DictationPhase::Inserting => false,
        }
    }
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
                now: OverlayLook::Hidden,
                covered: None,
            }),
        }
    }
}

impl NoticeReturn {
    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The overlay shows `look`: `place` puts it on the screen, and nothing
    /// else changes the overlay meanwhile, so a hide from another thread
    /// ([`NoticeReturn::showed`]) waits for it and then takes it down. The
    /// ticket of that show, which a notice keeps for its end. `place` must
    /// not call back into this.
    pub fn show(&self, look: OverlayLook, place: impl FnOnce()) -> NoticeTicket {
        let mut shown = self.shown();
        place();
        Self::took_on(&mut shown, look)
    }

    /// The overlay took on `look` (a hide, say); the ticket of that show.
    pub fn showed(&self, look: OverlayLook) -> NoticeTicket {
        Self::took_on(&mut self.shown(), look)
    }

    /// The state of the workflow whose show `ticket` is stands on the overlay
    /// until something else shows; nothing where something did already.
    pub fn stands(&self, ticket: NoticeTicket) {
        let mut shown = self.shown();
        if ticket == NoticeTicket(shown.looks) {
            shown.now = OverlayLook::State;
        }
    }

    /// The state that stands on the overlay applies no more, so a hide takes
    /// it down.
    pub fn stands_no_more(&self) {
        let mut shown = self.shown();
        if shown.now == OverlayLook::State {
            shown.now = OverlayLook::Other;
        }
    }

    /// The overlay is to hide; whether it does. A state that stands there
    /// stays: what asks is over (a key only tapped, a dictation without an
    /// overlay) and showed nothing.
    pub fn hide(&self) -> bool {
        let mut shown = self.shown();
        if shown.now == OverlayLook::State {
            return false;
        }
        Self::took_on(&mut shown, OverlayLook::Hidden);
        true
    }

    /// Whether the overlay is hidden, or shows only a state that stands there,
    /// so that it may be lent.
    pub fn is_free(&self) -> bool {
        Self::gives_way(&self.shown())
    }

    fn gives_way(shown: &Shown) -> bool {
        matches!(shown.now, OverlayLook::Hidden | OverlayLook::State)
    }

    /// The free overlay ([`NoticeReturn::is_free`]) is lent to an older dictation that still waits,
    /// whose newer ones are over (`insert_now`): `place` shows it, as in
    /// [`NoticeReturn::show`]. Whether it was; anything that shows keeps it.
    pub fn lend(&self, place: impl FnOnce()) -> bool {
        let mut shown = self.shown();
        if !Self::gives_way(&shown) {
            return false;
        }
        place();
        Self::took_on(&mut shown, OverlayLook::Lent);
        true
    }

    /// That dictation no longer waits: whether the overlay still shows it
    /// and the caller hides it; whatever showed since keeps it.
    pub fn is_lent(&self) -> bool {
        self.shown().now == OverlayLook::Lent
    }

    /// Whether a notice shows on the overlay now.
    pub fn notice_shows(&self) -> bool {
        self.shown().now == OverlayLook::Notice
    }

    /// Whether a notice on the overlay now will give it back to the
    /// recording it covers, as `now` says: a short message keeps away from
    /// it meanwhile, as from a recording's own overlay.
    pub fn holds_overlay(&self, now: OverlayNow) -> bool {
        let shown = self.shown();
        shown.now == OverlayLook::Notice
            && shown.covered.is_some_and(|covered| now.gives_back(covered))
    }

    fn took_on(shown: &mut Shown, look: OverlayLook) -> NoticeTicket {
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
            Some(recording) if now.gives_back(recording) => {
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
    use crate::transcription_coordinator::{DictationPhase, FlowStep};
    use std::sync::Arc;
    use std::time::Duration;

    /// What the fake overlay shows.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Screen {
        Hidden,
        Pill(u64),
        Live(u64),
        Notice(&'static str),
        Transcribing,
        Message(&'static str),
    }

    /// The app as far as the overlay goes: it tells [`NoticeReturn`] each
    /// look and carries out what a notice's end asks, as `overlay.rs` does.
    /// Like the app, the end of a recording under the Live overlay shows
    /// nothing new: the Live panel only turns to its work
    /// (`app_ports/dictation_flow.rs`, `Overlay::Working { streaming: true }`).
    #[derive(Default)]
    struct FakeOverlay {
        returns: NoticeReturn,
        sessions: RecordingSessions,
        screen: Mutex<Option<Screen>>,
        /// The coordinator's phase, as it publishes it.
        board: PhaseBoard,
        /// Whether the microphone records (`AudioRecordingManager::is_recording`).
        microphone: Mutex<bool>,
        /// The overlay is off for the dictation now.
        switched_off: Mutex<bool>,
        /// The current session uses the Live panel.
        live: Mutex<bool>,
        /// `OVERLAY_SESSION_SHOWING`: a recording or its work shows.
        session_showing: Mutex<bool>,
        /// `OVERLAY_SHOW_GENERATION`: counts the shows.
        shows: Mutex<u64>,
    }

    impl FakeOverlay {
        fn new() -> Arc<Self> {
            Arc::new(Self::default())
        }

        fn screen(&self) -> Screen {
            self.screen.lock().unwrap().unwrap_or(Screen::Hidden)
        }

        fn set_phase(&self, phase: DictationPhase) {
            self.board.publish(phase);
        }

        fn put(&self, screen: Screen) {
            *self.screen.lock().unwrap() = Some(screen);
            *self.shows.lock().unwrap() += 1;
        }

        fn show(&self, screen: Screen, look: OverlayLook) -> NoticeTicket {
            self.show_with(screen, look, || {})
        }

        /// Shows `screen` as `show_overlay_state_on_main` does; `meanwhile`
        /// runs while the window is placed.
        fn show_with(
            &self,
            screen: Screen,
            look: OverlayLook,
            meanwhile: impl FnOnce(),
        ) -> NoticeTicket {
            self.returns.show(look, || {
                meanwhile();
                self.put(screen);
            })
        }

        /// A recording's start runs and shows its pill or Live panel; the
        /// microphone isn't open yet.
        fn starting(&self, live: bool) -> u64 {
            self.set_phase(DictationPhase::Starting);
            let session = self.sessions.begin_for(&self.board);
            *self.live.lock().unwrap() = live;
            *self.session_showing.lock().unwrap() = true;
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

        /// The microphone opened.
        fn microphone_opens(&self) {
            *self.microphone.lock().unwrap() = true;
            self.set_phase(DictationPhase::Recording {
                locked: false,
                shown: true,
            });
        }

        /// A recording begins and shows its pill or Live panel.
        fn start(&self, live: bool) -> u64 {
            let session = self.starting(live);
            self.microphone_opens();
            session
        }

        /// A hold shortcut's key is only tapped: the microphone records
        /// secretly, no session begins and nothing shows.
        fn secret_tap(&self) {
            *self.microphone.lock().unwrap() = true;
            self.set_phase(DictationPhase::Recording {
                locked: false,
                shown: false,
            });
        }

        /// The coordinator publishes a start, which hasn't begun its
        /// session yet: the session is still the dictation's before.
        fn start_published(&self) {
            self.set_phase(DictationPhase::Starting);
        }

        /// The start is refused before its session begins (no model, say),
        /// and says why as `loading.rs` does: on the overlay unless a
        /// session owns it, else in the window and the tray only. Whether
        /// the overlay showed it.
        fn start_refused(&self, why: &'static str) -> bool {
            let on_overlay = !self.session_owns_overlay();
            if on_overlay {
                self.notice(why);
            }
            self.set_phase(DictationPhase::Idle);
            on_overlay
        }

        /// A dictation ended under a notice without a look of its own: its
        /// recording failed with another notice, which covers the same
        /// recording.
        fn failed_under_the_notice(&self, why: &'static str) -> NoticeTicket {
            *self.microphone.lock().unwrap() = false;
            let ticket = self.notice(why);
            self.done();
            ticket
        }

        /// A notice takes the overlay's place.
        fn notice(&self, name: &'static str) -> NoticeTicket {
            *self.session_showing.lock().unwrap() = false;
            self.show(Screen::Notice(name), OverlayLook::Notice)
        }

        /// The recording ends and its dictation works: the pill turns to
        /// "Transcribing…", the Live panel shows nothing new.
        fn end_recording(&self) {
            *self.microphone.lock().unwrap() = false;
            self.set_phase(DictationPhase::Processing {
                step: FlowStep::Transcribing,
                cancelled: false,
            });
            if !*self.live.lock().unwrap() {
                *self.session_showing.lock().unwrap() = true;
                self.show(Screen::Transcribing, OverlayLook::Other);
            }
        }

        /// The dictation is done.
        fn done(&self) {
            self.set_phase(DictationPhase::Idle);
        }

        /// The overlay is hidden.
        fn hide(&self) {
            self.returns.showed(OverlayLook::Other);
            *self.session_showing.lock().unwrap() = false;
            *self.live.lock().unwrap() = false;
            *self.screen.lock().unwrap() = Some(Screen::Hidden);
        }

        /// The person cancels: the recording stops and the overlay goes.
        fn cancel(&self) {
            *self.microphone.lock().unwrap() = false;
            self.done();
            self.hide();
        }

        /// The overlay as `overlay.rs` reads it at a notice's end.
        fn now(&self) -> OverlayNow {
            OverlayNow::of(
                &self.sessions,
                &self.board,
                !*self.switched_off.lock().unwrap(),
            )
        }

        /// `Surface::overlay_session_showing`: whether a short message
        /// keeps away.
        fn session_owns_overlay(&self) -> bool {
            *self.session_showing.lock().unwrap() || self.returns.holds_overlay(self.now())
        }

        /// A short message (the profile switched by key, or that there is one only)
        /// unless a session owns the overlay; what ends it after its time,
        /// as `show_timed_state` does.
        fn short_message(&self, name: &'static str) -> impl FnOnce() + '_ {
            let shown = !self.session_owns_overlay();
            let before = *self.shows.lock().unwrap();
            if shown {
                self.show(Screen::Message(name), OverlayLook::Other);
            }
            move || {
                if shown && *self.shows.lock().unwrap() == before + 1 {
                    self.hide();
                }
            }
        }

        fn over(&self, end: NoticeEnd) -> AfterNotice {
            let session = self.sessions.current();
            let after = self.returns.notice_over(end, self.now(), |live| {
                *self.session_showing.lock().unwrap() = true;
                self.put(if live {
                    Screen::Live(session)
                } else {
                    Screen::Pill(session)
                });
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
    fn a_dictation_that_ended_without_a_look_of_its_own_takes_the_overlay_with_it() {
        // The dictation ended while the notice showed, and nothing showed
        // since: no pill of a recording that doesn't run.
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        *app.microphone.lock().unwrap() = false;
        app.done();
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
        app.sessions.begin();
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
        *app.switched_off.lock().unwrap() = true;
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

    // 1. An old dictation's Live panel never comes back.
    #[test]
    fn an_ended_live_dictation_s_panel_never_comes_back_for_a_tapped_key() {
        let app = FakeOverlay::new();
        app.start(true);
        app.end_recording();
        let ticket = app.notice("paste failed");
        app.done();
        // A hold shortcut's key is only tapped: the microphone records
        // secretly in the same session.
        app.secret_tap();
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn a_notice_while_a_key_is_only_tapped_gives_back_nothing() {
        let app = FakeOverlay::new();
        app.start(false);
        let ticket = app.notice("server not reachable");
        app.cancel();
        app.secret_tap();
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        assert_eq!(app.screen(), Screen::Hidden);

        let app = FakeOverlay::new();
        app.secret_tap();
        let ticket = app.notice("paste failed");
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    // 2. A notice closed before the microphone is open.
    #[test]
    fn a_notice_closed_before_the_microphone_opened_gives_the_pill_back() {
        let app = FakeOverlay::new();
        let session = app.starting(false);
        app.notice("server not reachable");
        assert_eq!(app.close(), AfterNotice::Return { live: false });
        assert_eq!(app.screen(), Screen::Pill(session));
        app.microphone_opens();
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    #[test]
    fn a_notice_whose_time_is_up_before_the_microphone_opened_gives_the_live_panel_back() {
        let app = FakeOverlay::new();
        let session = app.starting(true);
        let ticket = app.notice("server not reachable");
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: true });
        assert_eq!(app.screen(), Screen::Live(session));
    }

    // 3. Another notice on top.
    #[test]
    fn a_short_message_while_a_notice_covers_the_recording_leaves_it_its_overlay() {
        let app = FakeOverlay::new();
        let session = app.start(false);
        let ticket = app.notice("server not reachable");
        let message_over = app.short_message("word list switched");
        assert_eq!(app.screen(), Screen::Notice("server not reachable"));
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: false });
        message_over();
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    #[test]
    fn a_short_message_over_a_notice_without_a_recording_shows() {
        let app = FakeOverlay::new();
        let ticket = app.notice("paste failed");
        let message_over = app.short_message("profile switched");
        assert_eq!(app.screen(), Screen::Message("profile switched"));
        assert_eq!(app.time_up(ticket), AfterNotice::Leave);
        message_over();
        assert_eq!(app.screen(), Screen::Hidden);
    }

    // 4. The pill and the Live panel alike show the work.
    #[test]
    fn a_live_recording_that_ended_under_the_notice_gets_its_working_panel_back() {
        let app = FakeOverlay::new();
        let session = app.start(true);
        let ticket = app.notice("server not reachable");
        app.end_recording();
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: true });
        assert_eq!(app.screen(), Screen::Live(session));
    }

    #[test]
    fn a_live_dictation_done_under_the_notice_takes_the_overlay_with_it() {
        let app = FakeOverlay::new();
        app.start(true);
        let ticket = app.notice("server not reachable");
        app.end_recording();
        app.done();
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn a_cancelled_live_dictation_still_at_work_gives_back_nothing() {
        let app = FakeOverlay::new();
        app.start(true);
        let ticket = app.notice("server not reachable");
        app.end_recording();
        app.set_phase(DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: true,
        });
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    // 5. A hide while the notice is placed.
    #[test]
    fn a_hide_while_the_notice_is_placed_takes_it_down() {
        let app = FakeOverlay::new();
        app.start(false);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let hider = Arc::clone(&app);
        let mut hiding = None;
        let ticket = app.show_with(Screen::Notice("paste failed"), OverlayLook::Notice, || {
            // A hide from another thread, between the look and the window.
            hiding = Some(std::thread::spawn(move || {
                hider.hide();
                let _ = done_tx.send(());
            }));
            let _ = done_rx.recv_timeout(Duration::from_millis(200));
        });
        hiding.unwrap().join().unwrap();
        // Neither its time nor a close leaves it standing.
        app.time_up(ticket);
        app.close();
        assert_eq!(app.screen(), Screen::Hidden);
    }

    // 6. A start that hasn't begun its session yet: the session is still
    // the dictation's before.
    #[test]
    fn a_start_refused_after_a_live_dictation_s_notice_says_why_on_the_overlay() {
        let app = FakeOverlay::new();
        app.start(true);
        app.end_recording();
        app.notice("paste failed");
        app.done();
        app.start_published();
        assert!(!app.session_owns_overlay(), "no recording of this start");
        assert!(app.start_refused("model missing"));
        assert_eq!(app.screen(), Screen::Notice("model missing"));
    }

    #[test]
    fn a_start_refused_after_a_pill_dictation_s_notice_says_why_on_the_overlay() {
        let app = FakeOverlay::new();
        app.start(false);
        app.notice("server not reachable");
        app.failed_under_the_notice("recording failed");
        app.start_published();
        assert!(!app.session_owns_overlay(), "no recording of this start");
        assert!(app.start_refused("model missing"));
        assert_eq!(app.screen(), Screen::Notice("model missing"));
    }

    #[test]
    fn a_live_dictation_s_notice_ending_while_a_start_runs_gives_back_no_old_panel() {
        let app = FakeOverlay::new();
        app.start(true);
        app.end_recording();
        let ticket = app.notice("paste failed");
        app.done();
        app.start_published();
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
        app.start_refused("model missing");
        assert_eq!(app.screen(), Screen::Notice("model missing"));
    }

    #[test]
    fn a_pill_dictation_s_notice_closed_while_a_start_runs_gives_back_no_old_pill() {
        let app = FakeOverlay::new();
        app.start(false);
        app.notice("server not reachable");
        app.failed_under_the_notice("recording failed");
        app.start_published();
        assert_eq!(app.close(), AfterNotice::Hide);
        assert_eq!(app.screen(), Screen::Hidden);
    }

    #[test]
    fn a_secret_recording_revealed_and_refused_says_why_and_gives_back_nothing_old() {
        let app = FakeOverlay::new();
        app.start(true);
        app.end_recording();
        let ticket = app.notice("paste failed");
        app.done();
        // A hold shortcut's key held past its tap: the secret recording
        // shows, and its reveal publishes the start.
        app.secret_tap();
        app.start_published();
        assert!(!app.session_owns_overlay(), "no recording of this start");
        assert_eq!(app.time_up(ticket), AfterNotice::Hide);
        assert!(app.start_refused("model missing"));
        assert_eq!(app.screen(), Screen::Notice("model missing"));
    }

    #[test]
    fn a_start_that_goes_on_after_the_old_notice_ended_gets_its_own_look_back() {
        let app = FakeOverlay::new();
        app.start(true);
        app.end_recording();
        let old = app.notice("paste failed");
        app.done();
        app.start_published();
        assert_eq!(app.time_up(old), AfterNotice::Hide);
        // The start goes on: its session begins and its pill shows.
        let session = app.starting(false);
        let ticket = app.notice("server not reachable");
        assert!(app.session_owns_overlay());
        assert_eq!(app.time_up(ticket), AfterNotice::Return { live: false });
        assert_eq!(app.screen(), Screen::Pill(session));
    }

    /// A state of the workflow that stands on the overlay gives way to an
    /// older dictation, and to no hide but its own.
    #[test]
    fn a_state_that_stands_gives_way_to_a_dictation_and_stays_at_its_hide() {
        let returns = NoticeReturn::default();
        returns.stands(returns.showed(OverlayLook::Other));
        assert!(!returns.hide(), "a dictation that showed nothing is over");
        assert!(returns.is_free());
        assert!(returns.lend(|| {}));
        assert!(returns.hide(), "the dictation's own look goes");
        returns.stands(returns.showed(OverlayLook::Other));
        returns.stands_no_more();
        assert!(!returns.is_free());
        assert!(returns.hide());
    }

    /// What showed or hid since keeps its look, and is no state that stands.
    #[test]
    fn a_state_stands_only_while_it_is_what_shows() {
        let returns = NoticeReturn::default();
        let state = returns.showed(OverlayLook::Other);
        assert!(returns.hide());
        returns.stands(state);
        assert!(returns.hide(), "hidden meanwhile");
        let state = returns.showed(OverlayLook::Other);
        returns.showed(OverlayLook::Notice);
        returns.stands(state);
        assert!(returns.notice_shows());
        returns.stands_no_more();
        assert!(returns.notice_shows());
        assert!(returns.hide());
    }

    /// The hidden overlay alone is lent to an older dictation, and only
    /// what still shows it is taken back.
    #[test]
    fn the_overlay_is_lent_only_while_nothing_else_shows() {
        let returns = NoticeReturn::default();
        for look in [
            OverlayLook::Recording(RecordingLook {
                session: 1,
                live: false,
            }),
            OverlayLook::Notice,
            OverlayLook::Other,
        ] {
            returns.showed(look);
            assert!(!returns.is_free(), "{look:?}");
            assert!(!returns.lend(|| panic!("{look:?} keeps it")));
            assert!(!returns.is_lent(), "{look:?}");
            returns.showed(OverlayLook::Hidden);
            assert!(returns.is_free());
            let mut placed = false;
            assert!(returns.lend(|| placed = true));
            assert!(placed && returns.is_lent());
            assert!(!returns.lend(|| panic!("lent already")));
            // It takes the lent overlay, which nobody takes back from it.
            returns.showed(look);
            assert!(!returns.is_lent(), "{look:?}");
        }
        // A notice over the lent overlay gives it to nobody: it hides, and
        // is free again.
        returns.showed(OverlayLook::Hidden);
        assert!(returns.lend(|| {}));
        let ticket = returns.showed(OverlayLook::Notice);
        let now = OverlayNow {
            session: 1,
            session_start: 1,
            phase: DictationPhase::Inserting,
            start: 1,
            enabled: true,
        };
        let after = returns.notice_over(NoticeEnd::TimeUp(ticket), now, |_| panic!("nothing"));
        assert_eq!(after, AfterNotice::Hide);
    }
}

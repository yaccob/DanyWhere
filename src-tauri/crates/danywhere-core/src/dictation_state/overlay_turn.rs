//! Whose turn the overlay is: the newest recording session's. A dictation
//! whose recording ended goes on (post-processing, pasting) while the next
//! one may already record; what the older one says at its end (hide the
//! overlay, a notice, "transcribing") is said only while it is still the
//! newest, checked and done in one step against the next one's begin
//! ([`RecordingSessions::begin`]). An older dictation's notice goes to the
//! window and the tray and waits for the overlay to be free
//! ([`RecordingSessions::overlay_free`]).

use std::sync::{MutexGuard, PoisonError};
use std::time::Instant;

use super::{RecordingSessions, NOTICE_RAISED_WITHIN};
use crate::notices::{Notice, NoticeSource};

/// What a dictation's notices reach: the app's notices and overlay, a
/// test's fake.
pub trait OverlayVoice {
    /// Raises `notice` in the window and the tray, and on the overlay.
    fn raise(&self, notice: Notice);
    /// Raises `notice` in the window and the tray only.
    fn raise_without_overlay(&self, notice: Notice);
    /// Ends the dictations' notice: one of them succeeded.
    fn clear_notice(&self);
    /// Whether a recording or a dictation's look has the overlay now.
    fn overlay_taken(&self) -> bool;
}

impl RecordingSessions {
    pub(super) fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn owed(&self) -> MutexGuard<'_, Option<Notice>> {
        self.owed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Taken after [`owed`](Self::owed) where both are.
    fn missing(&self) -> MutexGuard<'_, Option<Instant>> {
        self.owed_missing_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `act`, a change of the overlay by the dictation of `session`,
    /// if that is still the newest session; no session begins meanwhile.
    /// `None` when a newer one has the overlay: then nothing is done.
    pub fn if_current<R>(&self, session: u64, act: impl FnOnce() -> R) -> Option<R> {
        let _turn = self.turn();
        (self.current() == session).then(act)
    }

    /// The dictation of `session` raises `notice`: on the overlay while it
    /// is the newest session, else in the window and the tray, and on the
    /// overlay once it is free; at once where nothing has it.
    pub fn raise_for(&self, session: u64, notice: Notice, voice: &dyn OverlayVoice) {
        let _turn = self.turn();
        // Its own session's, or nobody's: on the overlay at once.
        if self.current() == session || !voice.overlay_taken() {
            *self.owed() = None;
            voice.raise(notice);
        } else {
            if notice.source == NoticeSource::Dictation {
                *self.owed() = Some(notice.clone());
                *self.missing() = None;
            }
            voice.raise_without_overlay(notice);
        }
    }

    /// The dictation of `session` succeeded: its source's notice ends,
    /// unless a newer session has the overlay, or an older dictation's
    /// notice still waits for it.
    pub fn clear_for(&self, session: u64, voice: &dyn OverlayVoice) {
        let _turn = self.turn();
        if self.current() == session && self.owed().is_none() {
            voice.clear_notice();
        }
    }

    /// `notice` couldn't take the overlay, which the last dictation still
    /// has: it shows there once that is hidden ([`overlay_free`]), in place
    /// of one waiting before.
    ///
    /// [`overlay_free`]: Self::overlay_free
    pub fn owe(&self, notice: Notice) {
        self.owe_while(notice, || true);
    }

    /// As [`owe`](Self::owe), but only if `showing` says, asked while the
    /// debt is held: a hide that begins meanwhile asks [`overlay_free`]
    /// only after the overlay is hidden, so it finds the notice owed, and
    /// where it had hidden before, `showing` says no and nothing is owed.
    /// Whether it was owed.
    ///
    /// [`overlay_free`]: Self::overlay_free
    pub fn owe_while(&self, notice: Notice, showing: impl FnOnce() -> bool) -> bool {
        let mut owed = self.owed();
        if !showing() {
            return false;
        }
        if notice.source == NoticeSource::Dictation {
            *owed = Some(notice);
            *self.missing() = None;
        }
        true
    }

    /// The overlay was hidden, while a recording runs (`recording`) or
    /// not: the older dictation's notice that waited for it, to show there
    /// now. Once.
    pub fn overlay_free(&self, recording: bool) -> Option<Notice> {
        if recording {
            return None;
        }
        self.owed().take()
    }

    /// Whether an older dictation's notice waits for the overlay: a
    /// restart now would never show it.
    pub fn notice_owed(&self) -> bool {
        self.owed().is_some()
    }

    /// [`RecordingSessions::notice_owed`] at `now` while the notice is
    /// still `active`; one that isn't is forgotten once it was missing for
    /// [`NOTICE_RAISED_WITHIN`] (`DictationState::notice_owed`): until then
    /// it may be owed and not raised yet, and still counts.
    pub fn notice_owed_while(
        &self,
        active: impl Fn(NoticeSource, crate::notices::NoticeCode) -> bool,
        now: Instant,
    ) -> bool {
        let mut owed = self.owed();
        let mut missing = self.missing();
        match owed.as_ref() {
            Some(notice) if active(notice.source, notice.code) => {
                *missing = None;
                true
            }
            Some(_) => {
                let since = *missing.get_or_insert(now);
                if now.saturating_duration_since(since) < NOTICE_RAISED_WITHIN {
                    return true;
                }
                *owed = None;
                *missing = None;
                false
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::NoticeCode;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;

    /// What the fake overlay shows.
    #[derive(Debug, Clone, PartialEq)]
    enum Look {
        Hidden,
        /// A recording's or a dictation's pill, "transcribing", the text.
        Session(u64),
        /// A notice, which fades by itself.
        Notice(NoticeCode),
    }

    /// The app as far as the overlay and the notices go.
    struct FakeApp {
        sessions: Arc<RecordingSessions>,
        look: Mutex<Look>,
        /// Every notice the window and the tray got, in order.
        window: Mutex<Vec<NoticeCode>>,
        cleared: Mutex<usize>,
    }

    impl FakeApp {
        fn new() -> Self {
            Self {
                sessions: Arc::new(RecordingSessions::default()),
                look: Mutex::new(Look::Hidden),
                window: Mutex::new(Vec::new()),
                cleared: Mutex::new(0),
            }
        }

        fn look(&self) -> Look {
            self.look.lock().unwrap().clone()
        }

        /// A recording begins and shows its overlay.
        fn start(&self) -> u64 {
            let session = self.sessions.begin();
            *self.look.lock().unwrap() = Look::Session(session);
            session
        }

        /// The overlay is hidden; as `overlay::hide_recording_overlay`
        /// does, it asks for a notice that waited for it.
        fn hide(&self) {
            *self.look.lock().unwrap() = Look::Hidden;
            if let Some(notice) = self.sessions.overlay_free(false) {
                *self.look.lock().unwrap() = Look::Notice(notice.code);
            }
        }
    }

    impl OverlayVoice for FakeApp {
        fn raise(&self, notice: Notice) {
            *self.look.lock().unwrap() = Look::Notice(notice.code);
            self.window.lock().unwrap().push(notice.code);
        }
        fn raise_without_overlay(&self, notice: Notice) {
            self.window.lock().unwrap().push(notice.code);
        }
        fn clear_notice(&self) {
            *self.cleared.lock().unwrap() += 1;
        }
        fn overlay_taken(&self) -> bool {
            matches!(self.look(), Look::Session(_))
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum End {
        /// The text is in: the overlay goes.
        Done,
        /// Escape or the tray: the overlay goes.
        Cancelled,
        /// Nothing came out: a notice.
        Failed(NoticeCode),
    }

    const ENDS: [End; 3] = [
        End::Done,
        End::Cancelled,
        End::Failed(NoticeCode::PasteFailed),
    ];

    /// The dictation of `session` ends as `end` says, through the turn.
    fn end(app: &FakeApp, session: u64, end: End) {
        match end {
            End::Done => {
                app.sessions.clear_for(session, app);
                app.sessions.if_current(session, || app.hide());
            }
            End::Cancelled => {
                app.sessions.if_current(session, || app.hide());
            }
            End::Failed(code) => {
                app.sessions
                    .raise_for(session, Notice::new(code, NoticeSource::Dictation), app);
            }
        }
    }

    /// A start refused while the last dictation still has the overlay (its
    /// text goes in): its notice is owed, shows once that overlay is hidden,
    /// once, and a recording that runs then keeps the overlay.
    #[test]
    fn a_notice_owed_to_the_overlay_shows_when_the_last_dictation_hides_it() {
        let app = FakeApp::new();
        let session = app.start();
        app.sessions.owe(Notice::new(
            NoticeCode::NoModelSelected,
            NoticeSource::Dictation,
        ));
        assert_eq!(app.look(), Look::Session(session), "not at once");
        app.sessions.if_current(session, || app.hide());
        assert_eq!(app.look(), Look::Notice(NoticeCode::NoModelSelected));
        app.hide();
        assert_eq!(app.look(), Look::Hidden, "once");

        let session = app.start();
        app.sessions.owe(Notice::new(
            NoticeCode::NoModelSelected,
            NoticeSource::Dictation,
        ));
        assert_eq!(app.sessions.overlay_free(true), None, "a recording runs");
        app.sessions.if_current(session, || app.hide());
        assert_eq!(app.look(), Look::Notice(NoticeCode::NoModelSelected));
        // Only a dictation's notice is owed.
        app.hide();
        app.sessions.owe(Notice::new(
            NoticeCode::UpdateAvailable,
            NoticeSource::Update,
        ));
        assert_eq!(app.sessions.overlay_free(false), None);
    }

    /// The overlay is hidden between the look at it and the debt: the hide's
    /// ask for a notice that waited meets the debt, or the notice isn't owed
    /// at all; it never lies there for a later overlay.
    #[test]
    fn a_notice_owed_while_the_overlay_hides_is_shown_or_not_owed_never_left() {
        let sessions = Arc::new(RecordingSessions::default());
        let notice = || Notice::new(NoticeCode::NoModelSelected, NoticeSource::Dictation);
        // Hidden already: nothing owed.
        assert!(!sessions.owe_while(notice(), || false));
        assert_eq!(sessions.overlay_free(false), None);
        // The hide asks while the debt is being made: it gets it.
        let hide = Arc::new(Mutex::new(None));
        let asking = {
            let sessions = sessions.clone();
            let hide = hide.clone();
            move || {
                let (told, wait) = mpsc::channel();
                let thread = std::thread::spawn(move || {
                    told.send(()).unwrap();
                    sessions.overlay_free(false)
                });
                wait.recv().unwrap();
                std::thread::sleep(Duration::from_millis(100));
                *hide.lock().unwrap() = Some(thread);
                true
            }
        };
        assert!(sessions.owe_while(notice(), asking));
        let found = hide.lock().unwrap().take().unwrap().join().unwrap();
        assert_eq!(found.map(|n| n.code), Some(NoticeCode::NoModelSelected));
    }

    #[test]
    fn two_dictations_that_overlap_never_leave_the_overlay_open_and_lose_no_failure() {
        for first in ENDS {
            for second in ENDS {
                for older_ends_first in [true, false] {
                    let app = FakeApp::new();
                    let older = app.start();
                    // The older one's recording ended; it pastes while the
                    // newer one records.
                    let newer = app.start();
                    let case = format!("{first:?}, {second:?}, older first: {older_ends_first}");
                    if older_ends_first {
                        end(&app, older, first);
                        assert_eq!(
                            app.look(),
                            Look::Session(newer),
                            "the older one leaves the newer one's overlay alone ({case})"
                        );
                        end(&app, newer, second);
                    } else {
                        end(&app, newer, second);
                        end(&app, older, first);
                    }
                    let look = app.look();
                    assert!(
                        !matches!(look, Look::Session(_)),
                        "the overlay stays open: {look:?} ({case})"
                    );
                    let failures = [first, second]
                        .iter()
                        .filter(|end| matches!(end, End::Failed(_)))
                        .count();
                    assert_eq!(
                        app.window.lock().unwrap().len(),
                        failures,
                        "every failure reaches the window and the tray ({case})"
                    );
                    if let End::Failed(code) = first {
                        if !matches!(second, End::Failed(_)) {
                            assert_eq!(
                                look,
                                Look::Notice(code),
                                "the older one's failure shows on the overlay once it is free ({case})"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_newer_dictation_that_succeeds_keeps_the_older_one_s_failure_until_it_showed() {
        let app = FakeApp::new();
        let older = app.start();
        let newer = app.start();
        end(&app, older, End::Failed(NoticeCode::PasteFailed));
        end(&app, newer, End::Done);
        assert_eq!(*app.cleared.lock().unwrap(), 0, "the failure isn't cleared");
        assert_eq!(app.look(), Look::Notice(NoticeCode::PasteFailed));
        // The next success ends it, as a success ends a notice.
        let third = app.start();
        end(&app, third, End::Done);
        assert_eq!(*app.cleared.lock().unwrap(), 1);
    }

    #[test]
    fn a_waiting_notice_shows_only_once_no_recording_runs() {
        let sessions = RecordingSessions::default();
        let app = FakeApp::new();
        let older = sessions.begin();
        let _newer = sessions.begin();
        *app.look.lock().unwrap() = Look::Session(2);
        sessions.raise_for(
            older,
            Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
            &app,
        );
        assert!(sessions.notice_owed(), "it waits");
        assert_eq!(sessions.overlay_free(true), None, "a recording has it");
        assert!(sessions.notice_owed(), "it still waits");
        assert_eq!(
            sessions.overlay_free(false).map(|notice| notice.code),
            Some(NoticeCode::PasteFailed)
        );
        assert!(!sessions.notice_owed(), "shown");
        assert_eq!(sessions.overlay_free(false), None, "once");
    }

    /// A notice owed to the overlay that the person dismissed in the
    /// window, or that a newer one replaced, waits no more: it would hold
    /// a restart for a replaced package up until the next dictation.
    #[test]
    fn a_notice_owed_and_dismissed_waits_no_more() {
        let sessions = RecordingSessions::default();
        let app = FakeApp::new();
        let older = sessions.begin();
        let _newer = sessions.begin();
        *app.look.lock().unwrap() = Look::Session(2);
        sessions.raise_for(
            older,
            Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
            &app,
        );
        let t0 = std::time::Instant::now();
        assert!(sessions.notice_owed_while(
            |source, code| { source == NoticeSource::Dictation && code == NoticeCode::PasteFailed },
            t0
        ));
        assert!(
            sessions.notice_owed_while(|_, _| false, t0),
            "missing a moment only: maybe not raised yet"
        );
        assert!(
            !sessions.notice_owed_while(|_, _| false, t0 + NOTICE_RAISED_WITHIN),
            "dismissed"
        );
        assert!(!sessions.notice_owed(), "forgotten");
        assert_eq!(sessions.overlay_free(false), None);
    }

    /// The restart's look takes the active notices first and asks whether
    /// one is owed afterwards (`app_ports::package_replaced`'s `busy`): a
    /// notice owed and raised between the two isn't among those it took,
    /// and must not be forgotten for that.
    #[test]
    fn a_notice_raised_after_the_look_took_the_active_ones_stays_owed() {
        let sessions = RecordingSessions::default();
        let app = FakeApp::new();
        let older = sessions.begin();
        let _newer = sessions.begin();
        *app.look.lock().unwrap() = Look::Session(2);
        // The look's first half: the notices active now, none.
        let active: Vec<(NoticeSource, NoticeCode)> = Vec::new();
        // The older dictation fails meanwhile: owed and raised.
        sessions.raise_for(
            older,
            Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
            &app,
        );
        assert_eq!(*app.window.lock().unwrap(), vec![NoticeCode::PasteFailed]);
        // The look's second half.
        let _ = sessions.notice_owed_while(
            |source, code| active.contains(&(source, code)),
            std::time::Instant::now(),
        );
        assert!(sessions.notice_owed(), "still owed to the overlay");
        assert_eq!(
            sessions.overlay_free(false).map(|notice| notice.code),
            Some(NoticeCode::PasteFailed),
            "shown once the overlay is free"
        );
    }

    #[test]
    fn the_older_one_s_change_is_done_before_the_next_session_begins() {
        // The older dictation looks and hides in one step: a recording that
        // begins meanwhile shows its overlay after the hide, never before.
        let app = Arc::new(FakeApp::new());
        let older = app.start();
        let (begun_tx, begun) = mpsc::channel();
        let starter = app.clone();
        let mut began_inside = None;
        app.sessions.if_current(older, || {
            std::thread::spawn(move || {
                let session = starter.start();
                let _ = begun_tx.send(session);
            });
            began_inside = Some(begun.recv_timeout(Duration::from_millis(200)).is_ok());
            app.hide();
        });
        assert_eq!(
            began_inside,
            Some(false),
            "the next session waited for the older one's change"
        );
        let newer = begun.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(app.look(), Look::Session(newer));
    }
}

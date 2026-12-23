//! The recording overlay follows the screen with the focus while it shows a
//! dictation (the user, 2026-11-16 and 2026-11-17): the app looks again
//! every [`LOOK_EVERY`] by the rule that chose the screen when the overlay
//! showed (the screen holding most of the window in front, else the one
//! with the mouse pointer, else the main screen; `overlay::screen` in the
//! app) and moves the overlay, at once, only where that gives another
//! screen. A poll rather than the observer of the application in front,
//! since a switch to another window of the same program (two browser
//! windows on two screens) changes no application.
//!
//! - Only the dictation's own looks follow ([`follows`]): its recording,
//!   its Live panel, "Transcribing" and "Post-processing". A notice, the
//!   clipboard's, "ready" and every other short message stays where it
//!   appeared, and stops the poll; a recording given back after a notice
//!   follows again.
//! - Where no window in front can be told, the overlay goes to the screen
//!   with the mouse pointer, or the main one, only once that lasted
//!   [`LOOKS_WITHOUT_WINDOW`] looks: while another application comes to the
//!   front a system may name no window for a moment (Windows'
//!   `GetForegroundWindow` then gives none), and the overlay would jump to
//!   the pointer and back.
//! - A screen is its position and size ([`Screen`]): a screen whose
//!   resolution changes counts as another and the overlay is placed again.
//! - Only where the app knows the window in front ([`runs_on`]): macOS and
//!   Windows. Linux reads neither the window in front nor the application
//!   (`window_capture`), so the overlay stays where it showed there, on
//!   X11 as on Wayland, where the layer shell puts it on one output.
//! - While the recording runs, the pill names the profile the dictation
//!   would end with if it ended now (`app_profiles::shown_if_it_ended_now`,
//!   the end's own rule: `choose_at_end`, and the end the release of the
//!   key that holds the recording would make, `PhaseBoard::end_if_let_go`,
//!   followed into that profile as `settle_at_end` follows it), asked at
//!   every look, so a change of the application in front, of the padlock or
//!   of the key that holds it counts at once; once it ended, the end's
//!   choice (`settle_at_end`) has the pill, and nothing the poll looked at
//!   comes after it ([`OverlayFollow::recording_ended`]).
//!
//! [`OverlayFollow`] decides; the app looks at the screen and places on its
//! main thread, where every show of the overlay runs, so a look's placement
//! never comes after a show's. The profile it asks for on the poll's own
//! thread.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::app_profiles::{shown_if_it_ended_now, shown_of, DictationProfile, OverlayProfile};
use crate::end_keys::EndChoice;
use crate::settings::AppSettings;

/// How often the overlay's screen is looked at while it follows.
pub const LOOK_EVERY: Duration = Duration::from_millis(250);

/// How many looks in a row must find no window in front, and the same other
/// screen by the mouse pointer or as the main screen, before the overlay
/// goes there: a second.
pub const LOOKS_WITHOUT_WINDOW: u32 = 4;

/// Whether the overlay's state `state` (the app's names: "recording",
/// "streaming", "transcribing", "processing", "notice", …) is a
/// dictation's own look, which follows the screen with the focus.
pub fn follows(state: &str) -> bool {
    matches!(
        state,
        "recording" | "streaming" | "transcribing" | "processing"
    )
}

/// The system and session the app runs in, as far as following goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    MacOs,
    Windows,
    X11,
    Wayland,
}

/// Whether the overlay follows the screen with the focus on `system`: only
/// where the app knows the window in front.
pub fn runs_on(system: System) -> bool {
    matches!(system, System::MacOs | System::Windows)
}

/// A screen as the system reports it: its position and size in its own
/// pixels. Two screens are the same only where both are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The screen a look of the poll found, and by what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub screen: Screen,
    /// It holds most of the window in front; else no window could be told,
    /// and it is the one with the mouse pointer or the main screen.
    pub by_window: bool,
}

/// What a look of the poll comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// The poll is over: the overlay hid, showed something that doesn't
    /// follow, or another poll took over.
    Stop,
    /// The overlay stays where it is.
    Stay,
    /// The overlay goes to `screen`, placed for `state`, the look it
    /// shows.
    Move { screen: Screen, state: String },
}

/// What the pill names of the dictation's profile once its recording
/// ended, after the end chose it (`settle_at_end`): `shown_by_poll` is
/// what the poll named last, if it named anything ([`OverlayFollow::
/// recording_ended`]), `settled` what the dictation ends with. The profile
/// to name again, where the poll left another on the pill than the end
/// settled on (a key that means nothing in the profile of the application
/// in front ends the dictation in the one it began in); `None`: nothing to
/// tell.
pub fn profile_after_end(
    shown_by_poll: Option<Option<OverlayProfile>>,
    settled: Option<OverlayProfile>,
) -> Option<Option<OverlayProfile>> {
    let shown_by_poll = shown_by_poll?;
    (shown_by_poll != settled).then_some(settled)
}

/// What a look at the pill's profile goes by
/// ([`OverlayFollow::look_at_profile`]).
#[derive(Clone, Copy)]
pub struct ProfileAsk<'a> {
    /// The stored settings.
    pub stored: &'a AppSettings,
    /// The dictation's own profile until now (`None`: the active one).
    pub start: Option<&'a DictationProfile>,
    /// The application in front, as `app_profiles::frontmost_if_choosing`
    /// looks it up.
    pub front: Option<&'a str>,
    /// The end the key that holds the recording would make by its release
    /// now (`PhaseBoard::end_if_let_go`, the coordinator's own steps, so a
    /// workflow changed on the page "Workflow" counts); `None`: no key holds
    /// it, or its release ends nothing, and a press of the profile it ends
    /// in would end it. Asked only where the application in front gives
    /// another profile.
    pub held: &'a dyn Fn() -> Option<EndChoice>,
}

/// The poll of the overlay's screen and the profile its pill names (see
/// the module). One per app, in `DictationState`.
#[derive(Debug, Default)]
pub struct OverlayFollow(Mutex<Follow>);

#[derive(Debug, Default)]
struct Follow {
    /// The poll running, 0 for none.
    poll: u64,
    /// The last poll begun.
    polls: u64,
    /// The look the overlay shows while it follows.
    state: Option<String>,
    /// The screen the overlay was placed on last.
    screen: Option<Screen>,
    /// The other screen the last looks found without a window in front, and
    /// how many of them in a row.
    without_window: Option<(Screen, u32)>,
    /// A look of the running poll was sent and isn't back yet.
    looking: bool,
    /// The profile the pill names, as far as the poll is concerned.
    profile: ProfileLooks,
}

#[derive(Debug, Default)]
struct ProfileLooks {
    /// The recording session the rest is about.
    session: u64,
    /// That session's recording ended: the end's choice has the pill.
    ended: bool,
    /// What the poll named, once it named anything.
    shown: Option<Option<OverlayProfile>>,
}

impl OverlayFollow {
    fn lock(&self) -> MutexGuard<'_, Follow> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The overlay was placed on `screen` (`None`: none was found) to show
    /// `state`, where the overlay follows (`follows_here`, [`runs_on`]) or
    /// doesn't. The poll to begin, where none runs and `state` follows;
    /// a state that doesn't follow ends the poll.
    pub fn placed(&self, state: &str, screen: Option<Screen>, follows_here: bool) -> Option<u64> {
        let mut follow = self.lock();
        if !(follows_here && follows(state)) {
            follow.end_poll();
            return None;
        }
        follow.state = Some(state.to_string());
        follow.screen = screen;
        follow.without_window = None;
        if follow.poll != 0 {
            return None;
        }
        follow.polls += 1;
        follow.poll = follow.polls;
        follow.looking = false;
        Some(follow.poll)
    }

    /// The overlay was placed on `screen` as it shows, by neither a show
    /// nor a look (its place was changed in the settings, or it took the
    /// room for what it says of a key lock): where a poll runs, its looks
    /// compare with that screen from here on, so the overlay never stays
    /// on a screen the poll doesn't know it is on.
    pub fn placed_again(&self, screen: Option<Screen>) {
        let mut follow = self.lock();
        if follow.poll != 0 && screen.is_some() {
            follow.screen = screen;
            follow.without_window = None;
        }
    }

    /// The overlay hid: the poll ends.
    pub fn stop(&self) {
        self.lock().end_poll();
    }

    /// Whether `poll` still runs.
    pub fn polling(&self, poll: u64) -> bool {
        poll != 0 && self.lock().poll == poll
    }

    /// Whether the poll `poll` sends a look now: while it runs, and only
    /// where its last look is back ([`OverlayFollow::look`]), so that looks
    /// never pile up on a main thread that is busy.
    pub fn begin_look(&self, poll: u64) -> bool {
        let mut follow = self.lock();
        if poll == 0 || follow.poll != poll || follow.looking {
            return false;
        }
        follow.looking = true;
        true
    }

    /// A look of `poll`, which found the overlay's screen to be `now`
    /// (`None`: no screen could be told, and the overlay stays; one found
    /// without a window in front counts only after
    /// [`LOOKS_WITHOUT_WINDOW`] looks); `place`
    /// places the overlay on the screen it moves to, for the look it shows,
    /// under this lock: a hide ([`OverlayFollow::stop`]) or a show
    /// ([`OverlayFollow::placed`]) from another thread comes before the
    /// look, which then places nothing, or after the placement, never in
    /// between. The look is back: the next may be sent.
    pub fn look(&self, poll: u64, now: Option<Found>, place: impl FnOnce(&Screen, &str)) -> Look {
        let mut follow = self.lock();
        if poll == 0 || follow.poll != poll {
            return Look::Stop;
        }
        follow.looking = false;
        if !follow.goes_to(now) {
            return Look::Stay;
        }
        let Some(Found { screen: now, .. }) = now else {
            return Look::Stay;
        };
        let Some(state) = follow.state.clone() else {
            return Look::Stop;
        };
        place(&now, &state);
        follow.screen = Some(now);
        Look::Move { screen: now, state }
    }

    /// One look of the poll `poll` at the profile the pill of recording
    /// session `session` names: it names the profile the dictation would
    /// end with if it ended now (`app_profiles::shown_if_it_ended_now`,
    /// the end's own rule, the key that holds the recording followed into
    /// the profile of the application in front as at the end), where that
    /// isn't what it names; `tell` names it, under this lock, so that no
    /// look's name comes after [`OverlayFollow::recording_ended`]. Asked
    /// at every look, so that whatever the answer depends on counts at
    /// once: the application in front, the padlock, the key that holds
    /// the recording, the profiles. Nothing while `poll` doesn't run or
    /// the recording ended.
    pub fn look_at_profile(
        &self,
        poll: u64,
        session: u64,
        ask: &ProfileAsk<'_>,
        tell: impl FnOnce(&Option<OverlayProfile>),
    ) {
        if !self.polling(poll) {
            return;
        }
        let start = shown_of(ask.stored, ask.start);
        let now = shown_if_it_ended_now(ask.stored, ask.start, ask.front, ask.held);
        let mut follow = self.lock();
        if poll == 0 || follow.poll != poll {
            return;
        }
        let looks = follow.profile_of(session);
        if looks.ended {
            return;
        }
        let named = looks.shown.clone().unwrap_or(start);
        if named == now {
            return;
        }
        tell(&now);
        looks.shown = Some(now);
    }

    /// The recording of session `session` ended: the poll names no profile
    /// for it any more. What it named last, if it named anything, for
    /// [`profile_after_end`].
    pub fn recording_ended(&self, session: u64) -> Option<Option<OverlayProfile>> {
        let mut follow = self.lock();
        let looks = follow.profile_of(session);
        looks.ended = true;
        looks.shown.take()
    }
}

impl OverlayFollow {
    /// The end of the recording of session `session`, in its order: the
    /// poll names no profile for it from here on
    /// ([`OverlayFollow::recording_ended`]), then `settle` chooses the
    /// dictation's profile (`app_profiles::settle_at_end`) and gives what
    /// the pill names of it now, then `tell` names that where the poll left
    /// another on the pill ([`profile_after_end`]). What `settle` gave.
    pub fn at_the_end<R>(
        &self,
        session: u64,
        settle: impl FnOnce() -> (R, Option<OverlayProfile>),
        tell: impl FnOnce(Option<OverlayProfile>),
    ) -> R {
        let named = self.recording_ended(session);
        let (settled, shown) = settle();
        if let Some(profile) = profile_after_end(named, shown) {
            tell(profile);
        }
        settled
    }
}

impl Follow {
    /// Whether the overlay goes to the screen a look found: to another one
    /// than it is on, at once where the window in front is there or where
    /// the overlay is on no known one, else once enough looks in a row found
    /// that one ([`LOOKS_WITHOUT_WINDOW`]).
    fn goes_to(&mut self, found: Option<Found>) -> bool {
        let before = self.without_window.take();
        let Some(found) = found.filter(|found| self.screen != Some(found.screen)) else {
            return false;
        };
        if found.by_window || self.screen.is_none() {
            return true;
        }
        let looks = match before {
            Some((screen, looks)) if screen == found.screen => looks + 1,
            _ => 1,
        };
        if looks < LOOKS_WITHOUT_WINDOW {
            self.without_window = Some((found.screen, looks));
        }
        looks >= LOOKS_WITHOUT_WINDOW
    }

    fn end_poll(&mut self) {
        self.poll = 0;
        self.state = None;
        self.screen = None;
        self.without_window = None;
        self.looking = false;
    }

    /// What the poll knows of recording session `session`'s profile; a
    /// newer session begins afresh.
    fn profile_of(&mut self, session: u64) -> &mut ProfileLooks {
        if self.profile.session != session {
            self.profile = ProfileLooks {
                session,
                ..ProfileLooks::default()
            };
        }
        &mut self.profile
    }
}

#[cfg(test)]
mod tests;

//! DanyWhere: the package replaced while DanyWhere runs. Homebrew's
//! `brew upgrade`, apt and dnf put a new version in the place of the
//! running one and leave the old process running: it would go on with its
//! old code and start the new package's helpers. So DanyWhere looks at its
//! package on disk now and then ([`PackageOnDisk`]), and once another
//! version lies there, readable and with every file unchanged for
//! [`SETTLED_AFTER`] ([`OnDisk::Whole`]'s `files`), it starts again as that
//! version, as soon as nothing runs that a restart would cut off or lose
//! ([`Busy`]): no dictation from its first press to its last key sent and
//! no work beside it (the update installer's gate, [`StartsGate`], which
//! holds new starts off in one step with the restart, so a press in that
//! moment is told as an update's restart), no press of the collected
//! context's keys queued or running, no typed key held back, no clipboard
//! still to be put back after a paste, no copy the person asked for under
//! way, no notice waiting for the overlay, the settings window not in use
//! and no text typed in it unsaved ([`WindowUse`]), no download, no entries
//! cleared from History that "Undo" can still bring back. Then the
//! window is taken off the screen and asked, while new starts still go, and
//! what runs looked at once more before and after they are held, so
//! nothing typed in the last moment goes with the restart. Collected
//! pieces, text and context alike, don't hold it up: their file keeps them
//! across the restart. Until then the person is told that the new version
//! waits ([`ReplacedHost::waiting`]). Once the app ends (a Quit, a signal,
//! [`Replaced::app_ends`]) nothing restarts any more, and a starter already
//! started is told to start nothing; the app tells the restart's own end
//! from any other by its exit code ([`RESTART_EXIT_CODE`]). A restart that
//! doesn't end the app within [`RESTART_GIVEN_UP_AFTER`], or whose starter
//! doesn't start, is given up: what it did is undone (its hold of new
//! starts, the window it took off the screen, its note, its starter, and
//! the end of the app it asked for, which the app then keeps from
//! happening, [`AppEnd::KeepRunning`]), and it is tried again later, at
//! most [`RESTART_TRIES_AT_MOST`] times in a row for one version (counted
//! anew once the running version lies on disk again): then the person is
//! told to quit and open DanyWhere again, for as long as that version lies
//! there.
//!
//! The notice's button "Restart Now" ([`Replaced::restart_now`]) asks for
//! the restart at once: the settings window, in which the person pressed
//! it, holds it up no more, nor does text typed there and not saved, which
//! the button names before ([`RestartNow`]); a field that saves as it is
//! left is left first, as before every Quit
//! ([`ReplacedHost::save_fields`]), so its text is never named as lost
//! ([`WindowUse::loses`]). Everything else of [`Busy`] is still waited for
//! and named under the button ([`WaitsFor`]), and the new version starts
//! with its window shown ([`restart_args`]).
//!
//! A restart that brought the same old version back (the package names a
//! version it isn't) is never tried again for that version: the restart
//! leaves a note ([`RestartNote`]) that the next start reads.
//!
//! Which copies look at all is [`watched`]: an app bundle on macOS and the
//! deb or rpm on Linux, never an AppImage, Windows (whose installer ends
//! the running app itself) or a development build.
//!
//! No clock and no disk of its own: the time is handed in, the disk and
//! the app are ports. No lock is held while the disk or the app is asked,
//! so whoever reads what the last look found ([`Replaced::last_seen_on_disk`],
//! a command on the main thread) never waits for either.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::install::StartsGate;
use super::version::Version;
use crate::app_windows::{self, OwnWindow};

/// How often the package on disk is looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(30);

/// How often it is looked at while another version is there and something
/// still runs: the restart follows the end of a dictation within this;
/// and while a restart is under way, so it is given up at
/// [`RESTART_GIVEN_UP_AFTER`] in fact, of which this is a part.
pub const LOOK_WHILE_WAITING: Duration = Duration::from_secs(5);

/// How long another version has to lie on disk, whole and the same at
/// every look, before it counts: a package manager replaces its files one
/// after the other (dpkg renames them in a run, Homebrew moves the bundle
/// away and the new one in), and a look in between finds them mixed.
pub const SETTLED_AFTER: Duration = Duration::from_secs(20);

/// How long a restart that began may take to end this process: one that
/// hasn't by then (the app's end hung) is given up, its hold of new
/// starts let go of, its starter told to start nothing, and tried again
/// from the beginning later. Well within the starters' own wait for the
/// old process ([`STARTERS_WAIT`]) at the looks' real pace, after which
/// Linux's asks it to end and macOS's starts the new version beside it:
/// the starter hears of the give-up while it still waits, and does
/// neither. Far beyond the
/// app's own end, which takes a second or two.
pub const RESTART_GIVEN_UP_AFTER: Duration = Duration::from_secs(45);

/// How long the app's starters wait for the old process to end before
/// they act on their own (Linux's asks it to end, macOS's starts the new
/// version beside it): the give-up has to come well before, at the looks'
/// real pace, and the app's starters keep to this.
pub const STARTERS_WAIT: Duration = Duration::from_secs(60);

/// How long the window, taken off the screen for a restart and asked
/// whether it holds text typed and not saved, has to answer: its answer
/// comes after whatever it told before ([`WindowUse::ask`]), so a slow way
/// from the page to the app costs time, never a draft. No answer keeps the
/// restart off ([`WindowUse::unsaved_by_answer`]).
pub const WINDOW_ANSWERS_WITHIN: Duration = Duration::from_secs(3);

// The looks during a restart fall on its give-up to the second.
const _: () = assert!(RESTART_GIVEN_UP_AFTER
    .as_secs()
    .is_multiple_of(LOOK_WHILE_WAITING.as_secs()));

/// How many restarts for one version may be given up in a row (a starter
/// that didn't start, an app that didn't end) before none is tried any
/// more for it: each takes the window off the screen and gives it back.
/// Then the person is told to quit and open DanyWhere again
/// ([`ReplacedHost::not_restarting`]).
pub const RESTART_TRIES_AT_MOST: u32 = 3;

/// The exit code the restart ends the app with ([`ReplacedHost::exit`]):
/// how the app tells the restart's own end from any other ([`Ending`]):
/// DanyWhere's own Quit (the tray's, ⌘Q, Ctrl+Q) and a signal end it with 0,
/// the system's (the Dock's, a log-out) without a code. EX_TEMPFAIL: the program comes back
/// at once.
pub const RESTART_EXIT_CODE: i32 = 75;

/// How long the settings window counts as in use after it was last used
/// while it stays open: somebody who left it for that long doesn't hold
/// the restart up any more ([`WindowUse`]).
pub const WINDOW_LEFT_AFTER: Duration = Duration::from_secs(10 * 60);

/// What a look at the package on disk found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnDisk {
    /// A package whose version and program can be read: its `version`,
    /// and `files`, what tells one state of its files from another (their
    /// sizes, times and places): while a package manager or the Finder
    /// still writes it, `files` changes from look to look.
    Whole { version: String, files: u64 },
    /// Its version or program can't be read: in the middle of a
    /// replacement, or removed.
    NotWhole,
}

impl OnDisk {
    /// A whole package of `version` whose files are `0` (tests).
    pub fn whole(version: impl Into<String>) -> Self {
        Self::Whole {
            version: version.into(),
            files: 0,
        }
    }

    /// The version, where a whole package names one.
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Whole { version, .. } => Some(version),
            Self::NotWhole => None,
        }
    }
}

/// The package on disk, read by the platform.
pub trait PackageOnDisk: Send + Sync + 'static {
    /// Its version and the state of its files.
    fn look(&self) -> OnDisk;
    /// Its version alone, where it can be read: for the update offer and
    /// the installer, which need no look at every file.
    fn version(&self) -> Option<String> {
        self.look().version().map(str::to_owned)
    }
}

/// The kind of copy that runs, as far as a replacement is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
    /// An app bundle on macOS (`DanyWhere.app`), from Homebrew's cask or
    /// dragged into place.
    MacBundle,
    /// The deb or rpm on Linux, replaced by apt, dnf, dpkg or rpm.
    LinuxPackage,
    /// The AppImage, which its own update replaces and restarts.
    AppImage,
    /// Windows: its installer ends the running DanyWhere itself before it
    /// replaces it (NSIS's `CheckIfAppIsRunning`).
    Windows,
    /// Anything else: a program outside a bundle, a build from source.
    Other,
}

/// Whether this copy looks at its package: a macOS bundle and a Linux
/// package, never in a development build unless it is tried out on
/// purpose (`tried_out`, a debug build's switch).
pub fn watched(kind: CopyKind, development_build: bool, tried_out: bool) -> bool {
    matches!(kind, CopyKind::MacBundle | CopyKind::LinuxPackage)
        && (!development_build || tried_out)
}

/// The version installed now, for the update offer: the running one, or
/// the one on disk where that is newer (Homebrew put it there while this
/// one ran), so "Update available" never names a version that is here.
pub fn installed_now(running: &str, on_disk: Option<&str>) -> String {
    match on_disk {
        Some(on_disk) if super::version::newer(on_disk, running) => on_disk.trim().to_string(),
        _ => running.to_string(),
    }
}

/// What runs or waits beside a dictation that a restart would cut off or
/// lose. A dictation itself is the gate's ([`StartsGate::idle`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Busy {
    /// A dictation records or is worked on, or work beside it runs.
    pub dictation: bool,
    /// A press of the collected context's keys is queued or runs (a
    /// selection read, a piece written): the restart would drop it.
    /// Collected pieces themselves don't hold it up: their file keeps
    /// them, text and context alike, and the next start reads it.
    pub context_keys: bool,
    /// Keys typed during a dictation are held back ("Forward Typed Keys").
    pub typed_keys: bool,
    /// A paste's clipboard is still to be put back once the application
    /// in front picked the dictation up: a restart would put it back at
    /// once, before a slow application read the dictation.
    pub clipboard: bool,
    /// A window of the app's own is in use or holds text typed and not saved
    /// ([`WindowUse::in_use`]).
    pub window: bool,
    /// A model downloads.
    pub download: bool,
    /// A copy the person asked for ("Copy Last Transcript", a copy
    /// button) waits for a paste or is being written.
    pub copy: bool,
    /// A notice waits for the overlay to be free (a dictation's, or keys
    /// not sent): it would never show.
    pub notice: bool,
    /// DanyWhere's own update loads, installs or waits to restart.
    pub update: bool,
    /// Entries cleared from History can still be brought back with
    /// "Undo", or are being deleted: a restart would delete them at once,
    /// and take the seconds left for "Undo".
    pub history_clear: bool,
}

impl Busy {
    pub fn any(&self) -> bool {
        self.dictation
            || self.context_keys
            || self.typed_keys
            || self.clipboard
            || self.window
            || self.download
            || self.copy
            || self.notice
            || self.update
            || self.history_clear
    }
}

/// The app's own windows, as one, as the system shows them now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowLook {
    /// Shown: not hidden (closed to the tray).
    pub shown: bool,
    /// Minimized to the Dock or the taskbar. Linux on Wayland never says
    /// so (GTK learns nothing of it there): a minimized window counts as
    /// shown, and holds the restart up only as long as a shown one does.
    pub minimized: bool,
}

impl WindowLook {
    /// All of the app's own `windows` as one: shown where any of them is.
    pub fn of(windows: &[OwnWindow]) -> Self {
        Self {
            shown: windows.iter().any(|window| {
                app_windows::is_own(&window.label) && window.visible && !window.minimized
            }),
            minimized: false,
        }
    }
}

/// Whether the settings window holds the restart up: while it, or any other
/// window of the app's own, holds text typed and not saved (told by each
/// window at each change, `unsaved`), however it shows, since only that
/// window keeps the text and a restart would take it; else while somebody
/// works in it: it is shown, not minimized, and was used less than
/// [`WINDOW_LEFT_AFTER`] ago: a key, a click or a scroll in it (told by the
/// window, at most every [`WINDOW_USE_TOLD_EVERY`]), or the person opening
/// it (the tray, the Dock, a second start) ([`WindowSignal`]). Its focus is
/// no use: DanyWhere shows and focuses the window itself at a start that
/// asks for a permission or offers something, also one started hidden,
/// while nobody may be at the computer. A window shown and left alone,
/// focused or not, doesn't hold the restart up for longer; the restart
/// comes back without a window, as it started.
#[derive(Debug, Default)]
pub struct WindowUse {
    state: Mutex<WindowState>,
    /// Woken by an answer to [`WindowUse::ask`].
    answered: std::sync::Condvar,
}

#[derive(Debug, Default)]
struct WindowState {
    last_used: Option<Instant>,
    /// The windows that hold text typed and not saved, by their labels.
    unsaved: BTreeSet<String>,
    /// Those of them whose text leaving its field doesn't save.
    lost: BTreeSet<String>,
    /// The number of the last question to the windows, those that haven't
    /// answered it yet, and whether one answered that it holds text.
    asked: u32,
    unheard: BTreeSet<String>,
    typed: bool,
    /// Questions in a row that got no answer.
    unanswered: u32,
}

impl WindowState {
    /// `window` holds text typed and not saved (`unsaved`), or no more.
    fn tells(&mut self, window: &str, unsaved: bool) {
        if unsaved {
            self.unsaved.insert(window.to_string());
        } else {
            self.unsaved.remove(window);
            self.lost.remove(window);
        }
    }

    /// What the windows answered the last question; `None` while one that
    /// may hold text hasn't.
    fn answer(&self) -> Option<bool> {
        (self.typed || self.unheard.is_empty()).then_some(self.typed)
    }
}

/// How many questions in a row the window may leave without an answer
/// before its last word counts ([`WindowUse::unsaved_by_answer`]): a page
/// that doesn't run any more (WebKitGTK's web process ended and wasn't
/// loaded again) can't hold the restart off for ever.
pub const UNANSWERED_AT_MOST: u32 = 3;

/// What the app hears of the settings window ([`WindowUse::heard`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSignal {
    /// It got or lost the focus: also when DanyWhere showed it itself.
    Focused,
    /// A key, a click, a scroll or a touch came in it.
    Input,
    /// The person opened it: the tray's menu or icon, the Dock, a second
    /// start.
    OpenedByPerson,
}

/// How often the window tells a use at most.
pub const WINDOW_USE_TOLD_EVERY: Duration = Duration::from_secs(30);

impl WindowUse {
    /// `signal` came from the window at `now`: an input or the person's
    /// opening is a use, its focus isn't.
    pub fn heard(&self, signal: WindowSignal, now: Instant) {
        match signal {
            WindowSignal::Focused => {}
            WindowSignal::Input | WindowSignal::OpenedByPerson => self.used(now),
        }
    }

    fn state(&self) -> MutexGuard<'_, WindowState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window was used at `now`.
    pub fn used(&self, now: Instant) {
        let mut state = self.state();
        if state.last_used.is_none_or(|last| last < now) {
            state.last_used = Some(now);
        }
    }

    /// Whether `window` holds text typed and not saved: its own word, which
    /// says nothing of another window's text.
    pub fn unsaved(&self, window: &str, unsaved: bool) {
        self.state().tells(window, unsaved);
    }

    /// Whether text `window` holds typed and not saved is lost with a
    /// restart that has the field with the cursor left first
    /// ([`ReplacedHost::save_fields`]): not that of a field which saves as
    /// it is left, though it holds a restart by itself up
    /// ([`WindowUse::unsaved`]). Told after that word, and over with it.
    pub fn loses(&self, window: &str, lost: bool) {
        let mut state = self.state();
        if lost {
            state.lost.insert(window.to_string());
        } else {
            state.lost.remove(window);
        }
    }

    /// Whether any window holds text such a restart loses, by its last word.
    pub fn loses_typed(&self) -> bool {
        !self.state().lost.is_empty()
    }

    /// Whether the window was used at `since` or later: a key, a click or
    /// the person's opening, also of a window hidden now (it was taken off
    /// the screen for the restart meanwhile).
    pub fn used_since(&self, since: Instant) -> bool {
        self.state().last_used.is_some_and(|last| last >= since)
    }

    /// A new question to `windows` whether they hold text typed and not
    /// saved: its number, which each answer names ([`WindowUse::answered`]).
    /// Asked once the window is off the screen, so its answer comes after
    /// whatever it told before, however slow its way to the app is.
    pub fn ask(&self, windows: &[String]) -> u32 {
        let mut state = self.state();
        state.asked = state.asked.wrapping_add(1);
        state.unheard = windows.iter().cloned().collect();
        state.typed = false;
        state.asked
    }

    /// `window` answered question `asked`: it holds text typed and not
    /// saved (`unsaved`) or not. An answer to an older question is only
    /// what it holds now.
    pub fn answered(&self, window: &str, asked: u32, unsaved: bool) {
        let mut state = self.state();
        state.tells(window, unsaved);
        if asked == state.asked {
            state.unheard.remove(window);
            state.typed |= unsaved;
            self.answered.notify_all();
        }
    }

    /// Waits up to `within` for the answers to question `asked`: whether
    /// one of the windows holds text typed and not saved, which the first
    /// that does settles; `None` where a window didn't answer (a page that
    /// doesn't run, a window gone) and no other holds any.
    pub fn answer_within(&self, asked: u32, within: Duration) -> Option<bool> {
        let state = self.state();
        let (state, _) = self
            .answered
            .wait_timeout_while(state, within, |state| {
                state.asked == asked && state.answer().is_none()
            })
            .unwrap_or_else(PoisonError::into_inner);
        if state.asked == asked {
            state.answer()
        } else {
            None
        }
    }

    /// What a question's answer (`None`: none came in time) means for the
    /// restart: text typed and not saved, or not known, keeps it off,
    /// except that after [`UNANSWERED_AT_MOST`] questions in a row without
    /// an answer the windows' last word counts.
    pub fn unsaved_by_answer(&self, answer: Option<bool>) -> bool {
        let mut state = self.state();
        match answer {
            Some(unsaved) => {
                state.unanswered = 0;
                unsaved
            }
            None => {
                state.unanswered = state.unanswered.saturating_add(1);
                state.unanswered < UNANSWERED_AT_MOST || !state.unsaved.is_empty()
            }
        }
    }

    /// The page of `window` was loaded anew (a reload, a web process that
    /// crashed and was loaded again) or the window is gone: whatever was
    /// typed there is gone with it, and holds nothing up any more.
    pub fn page_gone(&self, window: &str) {
        self.unsaved(window, false);
    }

    /// Whether the window looked at as `look` is in use at `now`.
    pub fn in_use(&self, look: WindowLook, now: Instant) -> bool {
        let state = self.state();
        if !state.unsaved.is_empty() {
            return true;
        }
        if !look.shown || look.minimized {
            return false;
        }
        state
            .last_used
            .is_some_and(|last| now.saturating_duration_since(last) < WINDOW_LEFT_AFTER)
    }
}

/// What the notice "New version installed" offers with its button
/// "Restart Now", and what came of a press ([`Replaced::restart_now`]): told
/// to the window at each change ([`ReplacedHost::restart_now_changed`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RestartNow {
    /// No version waits for a restart: no button.
    #[default]
    NotOffered,
    /// `version` waits for a restart: the button. `unsaved_text`: the
    /// window holds text typed that a restart now loses ([`WindowUse::loses`]).
    Offered { version: String, unsaved_text: bool },
    /// Pressed: DanyWhere restarts as `version` as soon as what it
    /// `waits_for` is over.
    Waiting {
        version: String,
        waits_for: Vec<WaitsFor>,
        unsaved_text: bool,
    },
    /// Pressed: DanyWhere ends and starts again as `version`.
    Restarting { version: String },
}

/// What a restart the person asked for waits for: whatever runs that a
/// restart would cut off ([`Busy`], without the window, in which the person
/// pressed it).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum WaitsFor {
    /// A dictation records or is worked on.
    Dictation,
    /// A History job or other work beside a dictation ("Paste Last", a
    /// file transcribed).
    Work,
    /// A press of the collected context's keys.
    ContextKeys,
    /// Keys typed during a dictation and held back.
    TypedKeys,
    /// A paste's clipboard still to be put back.
    Clipboard,
    /// A model's download.
    Download,
    /// A copy the person asked for.
    Copy,
    /// A notice waiting for the overlay.
    Notice,
    /// DanyWhere's own update.
    Update,
    /// Entries cleared from History: the seconds for "Undo", then their
    /// deletion.
    HistoryClear,
}

/// Kept on disk by a restart for a replaced package: which version
/// restarted (`from`) for which (`to`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestartNote {
    pub from: String,
    pub to: String,
}

/// The app as the restart needs it.
pub trait ReplacedHost: Send + Sync + 'static {
    /// What runs or waits now, besides a dictation.
    fn busy(&self) -> Busy;
    /// Tells the person that `version` waits for a restart (`Some`), or
    /// that nothing waits any more (`None`, which also ends what
    /// [`ReplacedHost::not_restarting`] told); told at each change only.
    fn waiting(&self, version: Option<&str>);
    /// Tells the person that `version` lies on disk and DanyWhere doesn't
    /// start again as it by itself: its restarts were given up
    /// [`RESTART_TRIES_AT_MOST`] times in a row. They quit and open it.
    fn not_restarting(&self, version: &str);
    /// Keeps the note on disk, or lets it go.
    fn keep_note(&self, note: Option<&RestartNote>);
    /// Takes the app's own windows off the screen where they show, so
    /// nothing more can be typed into them, and asks each whether it holds
    /// text typed and not saved, waiting for their answers
    /// ([`WindowUse::ask`]): what came of it, all windows as one.
    fn shut_window(&self) -> WindowShut;
    /// Whether the settings window was used at `since` or later
    /// ([`WindowUse::used_since`]): a key or click in it, or the person
    /// opening it, also while it was being taken off the screen.
    fn window_used_since(&self, since: Instant) -> bool;
    /// Shows the windows again that [`ReplacedHost::shut_window`] took off
    /// for a restart that doesn't come: with the focus and in front the one
    /// that had it (`focus`), else without taking the focus or coming in front of
    /// the application in front now.
    fn reopen_window(&self, focus: bool);
    /// Lets go of a word to a starter to start nothing that an earlier
    /// restart left ([`ReplacedHost::stop_starter`]).
    fn forget_stop(&self);
    /// Starts the program that waits for this process to end and then
    /// starts the package on disk: hidden, or with the settings window
    /// shown (`shown`: the person asked for the restart in it, whatever
    /// the setting to start hidden says); whether it started.
    fn start_restarter(&self, shown: bool) -> bool;
    /// Tells a starter that runs, or one about to start, to start nothing:
    /// the person quit, or the restart was given up.
    fn stop_starter(&self);
    /// Asks the app to end for the restart, with [`RESTART_EXIT_CODE`], so
    /// that it tells this end from any other ([`Ending::OwnRestart`]).
    fn exit(&self);
    /// Has the field with the cursor left in the app's own windows, which
    /// saves one that saves as it is left, and waits until that is stored,
    /// [`WINDOW_ANSWERS_WITHIN`] at most: before a restart the person asked
    /// for, as before their Quit (`crate::quit`).
    fn save_fields(&self);
    /// Whether the settings window holds text typed that a restart the
    /// person asks for loses ([`WindowUse::loses_typed`]): named before.
    fn holds_unsaved_text(&self) -> bool;
    /// Tells the window what the notice's button offers now, at each
    /// change only ([`RestartNow`]).
    fn restart_now_changed(&self, now: &RestartNow);
}

/// What a press of "Restart Now" came to ([`Replaced::restart_now`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// The restart is asked for: a look is due at once, which restarts
    /// where nothing runs.
    Asked,
    /// It was asked for already, or is under way: nothing more.
    AlreadyAsked,
    /// No version waits for a restart: nothing to do (a window that still
    /// shows the button after the notice ended).
    NotOffered,
}

/// What [`ReplacedHost::shut_window`] came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowShut {
    /// A window showed and was taken off the screen.
    pub was_shown: bool,
    /// One had the focus then.
    pub had_focus: bool,
    /// A window holds text typed and not saved, by its answer, or one
    /// didn't answer: either keeps the restart off.
    pub unsaved_or_unknown: bool,
}

/// How an end of the app came ([`Replaced::app_ends`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The person's own Quit: the tray's, the menu bar's, the window's.
    Person,
    /// The end the restart asked for itself ([`ReplacedHost::exit`]), told
    /// by its exit code ([`RESTART_EXIT_CODE`]).
    OwnRestart,
    /// A signal (TERM, INT, HUP): also the one Linux's starter sends the
    /// old process once it waited for it long enough.
    Signal,
    /// Any other end the app hears of: the Dock's Quit, a log-out,
    /// the last window closed.
    Other,
}

/// What an end of the app means for a restart ([`Replaced::app_ends`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnd {
    /// No restart had begun: none will.
    NoRestart,
    /// A restart had begun and this end isn't its own: its starter is to
    /// start nothing ([`ReplacedHost::stop_starter`]).
    StopStarter,
    /// The restart's own end of the app.
    Restarts,
    /// The end the restart asked for, after it was given up: the app keeps
    /// it from happening and runs on.
    KeepRunning,
}

/// Tells the person that `version` waits for a restart (`Some`), or ends
/// that notice (`None`), as [`ReplacedHost::waiting`] is asked: its own
/// source, so the notice of a package for another processor stays.
pub fn tell_waiting<A: crate::notices::NoticeStoreHost>(app: &A, version: Option<&str>) {
    use crate::notices::{self, Notice, NoticeCode, NoticeSource};
    match version {
        Some(version) => notices::raise_without_overlay(
            app,
            Notice::new(NoticeCode::PackageReplaced, NoticeSource::Replaced)
                .with_detail(version.to_string()),
        ),
        // Either notice of this source: the one that says it waits, and the
        // one that says it doesn't restart by itself.
        None => notices::clear_matching(app, NoticeSource::Replaced, None),
    }
}

/// Tells the person that `version` lies on disk and DanyWhere doesn't
/// start again as it by itself ([`ReplacedHost::not_restarting`]): in the
/// place of the notice that it waits, which has the same source.
pub fn tell_not_restarting<A: crate::notices::NoticeStoreHost>(app: &A, version: &str) {
    use crate::notices::{self, Notice, NoticeCode, NoticeSource};
    notices::raise_without_overlay(
        app,
        Notice::new(NoticeCode::PackageReplacedNoRestart, NoticeSource::Replaced)
            .with_detail(version.to_string()),
    );
}

/// The switch that starts DanyWhere hidden.
pub const START_HIDDEN: &str = "--start-hidden";

/// The switch that starts DanyWhere with its window shown, whatever the
/// setting to start hidden says: after a restart the person asked for in
/// the window ([`ReplacedHost::start_restarter`]).
pub const SHOW_WINDOW: &str = "--show-window";

/// The arguments a restart starts the new version with: this process's
/// `args`, without the switch for the window of the start before, and with
/// the one for this restart: the window shown where the person asked for
/// the restart in it (`shown`), else hidden.
pub fn restart_args(args: Vec<std::ffi::OsString>, shown: bool) -> Vec<std::ffi::OsString> {
    let mut args: Vec<_> = args
        .into_iter()
        .filter(|arg| arg != START_HIDDEN && arg != SHOW_WINDOW)
        .collect();
    args.push(if shown { SHOW_WINDOW } else { START_HIDDEN }.into());
    args
}

/// What a look came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The running version is on disk, or nothing whole.
    Nothing,
    /// Another version lies there, not long enough yet.
    Settling(String),
    /// Another version lies there whose restart brought this one back
    /// before (never again in this run), or whose restarts were given up
    /// [`RESTART_TRIES_AT_MOST`] times in a row (not until the running
    /// version lay there again).
    Refused(String),
    /// Another version waits for what runs.
    Waits { version: String, busy: Busy },
    /// DanyWhere restarts as `version`.
    Restarts(String),
}

impl Step {
    /// How long until the next look.
    pub fn next_look(&self) -> Duration {
        match self {
            Self::Settling(_) => LOOK_WHILE_WAITING.min(SETTLED_AFTER),
            Self::Waits { .. } | Self::Restarts(_) => LOOK_WHILE_WAITING,
            Self::Nothing | Self::Refused(_) => LOOK_EVERY,
        }
    }
}

fn same_version(a: &str, b: &str) -> bool {
    match (Version::parse(a), Version::parse(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a.trim() == b.trim(),
    }
}

/// What the person was told of a version on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Told {
    /// It waits for a restart ([`ReplacedHost::waiting`]).
    Waiting(String),
    /// It doesn't restart by itself: they quit and open DanyWhere
    /// ([`ReplacedHost::not_restarting`]).
    NotRestarting(String),
}

struct Watch {
    /// Another version seen with the state of its files, and since when
    /// neither changed.
    candidate: Option<(String, u64, Instant)>,
    /// What the person was told, while it holds.
    told: Option<Told>,
    /// The version whose restart brought this one back (the note): never
    /// tried again in this run, whatever else is given up.
    refused_by_note: Option<String>,
    /// The versions whose restarts were given up [`RESTART_TRIES_AT_MOST`]
    /// times in a row: not tried again until the running version lies on
    /// disk again, after which a version that comes anew is tried anew.
    given_up_for_good: Vec<String>,
    /// The restart began, at that moment: nothing more until it is given
    /// up ([`RESTART_GIVEN_UP_AFTER`]).
    restarting: Option<Instant>,
    /// The app heard the restart's own end ([`Ending::OwnRestart`]): the
    /// end that follows it (`RunEvent::Exit`) is its own too.
    own_end_heard: bool,
    /// What the restart did to the settings window: given up, it shows it
    /// again where it took it off the screen.
    window_shut: Option<WindowShut>,
    /// No restart is tried before this moment: one whose starter didn't
    /// start isn't tried again at once, which would take the window off
    /// the screen and give it back at every look.
    not_before: Option<Instant>,
    /// The version whose restarts were given up, and how many in a row:
    /// counted anew once the running version lies on disk again.
    given_up: Option<(String, u32)>,
    /// The app ends: no restart any more.
    ending: bool,
    /// The version of the whole package the last look found.
    seen: Option<String>,
    /// The person pressed "Restart Now" for the version that waits, and
    /// what the restart waited for at the last look: the window doesn't
    /// hold it up, everything else does.
    asked: Option<Vec<WaitsFor>>,
    /// What the window was told of the button last.
    told_button: RestartNow,
}

/// Looks at the package on disk and restarts into another version once
/// nothing runs. One per app.
pub struct Replaced {
    running: String,
    disk: Box<dyn PackageOnDisk>,
    gate: Box<dyn StartsGate>,
    host: Box<dyn ReplacedHost>,
    watch: Mutex<Watch>,
    /// Held for a whole look, so two looks never run at once; never taken
    /// by anybody else.
    looking: Mutex<()>,
}

impl Replaced {
    /// `running`: this program's version; `note`: what the restart before
    /// kept. A note from another version is done and goes; one from this
    /// version says its restart brought this version back.
    pub fn new(
        running: impl Into<String>,
        note: Option<RestartNote>,
        disk: impl PackageOnDisk,
        gate: impl StartsGate,
        host: impl ReplacedHost,
    ) -> Self {
        let running = running.into();
        let refused_by_note = match note {
            Some(note) if same_version(&note.from, &running) => {
                log::warn!(
                    "Package: the restart for {} brought {running} back; not tried again for it",
                    note.to
                );
                Some(note.to)
            }
            Some(_) => {
                host.keep_note(None);
                None
            }
            None => None,
        };
        Self {
            running,
            disk: Box::new(disk),
            gate: Box::new(gate),
            host: Box::new(host),
            watch: Mutex::new(Watch {
                candidate: None,
                told: None,
                refused_by_note,
                given_up_for_good: Vec::new(),
                restarting: None,
                own_end_heard: false,
                window_shut: None,
                not_before: None,
                given_up: None,
                ending: false,
                seen: None,
                asked: None,
                told_button: RestartNow::NotOffered,
            }),
            looking: Mutex::new(()),
        }
    }

    fn watch(&self) -> MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The version on disk now, where it can be read: what is installed,
    /// for the update offer and the installer.
    pub fn version_on_disk(&self) -> Option<String> {
        self.disk.version()
    }

    /// The version of the whole package the last look found, without a
    /// look of its own: for whoever may not wait for the disk (a command
    /// on the main thread). Never waits for a look under way.
    pub fn last_seen_on_disk(&self) -> Option<String> {
        self.watch().seen.clone()
    }

    /// The person pressed "Restart Now" in the notice that a version
    /// waits: from now on the window, in which they pressed it, holds the
    /// restart up no more, nor does text typed in it and not saved, which
    /// the button named; everything else that runs still does, and the
    /// window is told what. The caller has a look made at once, off the
    /// main thread ([`Replaced::look`]). A second press, or one while the
    /// restart is under way, does nothing; one with no version waiting
    /// neither.
    pub fn restart_now(&self) -> Pressed {
        let pressed = {
            let mut watch = self.watch();
            if watch.ending || !matches!(watch.told, Some(Told::Waiting(_))) {
                Pressed::NotOffered
            } else if watch.asked.is_some() || watch.restarting.is_some() {
                Pressed::AlreadyAsked
            } else {
                watch.asked = Some(Vec::new());
                Pressed::Asked
            }
        };
        if pressed == Pressed::Asked {
            log::info!("Package: the person asked for the restart now");
            self.tell_restart_now();
        }
        pressed
    }

    /// What the notice's button offers now.
    pub fn restart_now_state(&self) -> RestartNow {
        let unsaved_text = self.host.holds_unsaved_text();
        Self::button_of(&self.watch(), unsaved_text)
    }

    fn button_of(watch: &Watch, unsaved_text: bool) -> RestartNow {
        let Some(Told::Waiting(version)) = &watch.told else {
            return RestartNow::NotOffered;
        };
        let version = version.clone();
        if watch.ending {
            return RestartNow::NotOffered;
        }
        if watch.restarting.is_some() {
            return RestartNow::Restarting { version };
        }
        match &watch.asked {
            Some(waits_for) => RestartNow::Waiting {
                version,
                waits_for: waits_for.clone(),
                unsaved_text,
            },
            None => RestartNow::Offered {
                version,
                unsaved_text,
            },
        }
    }

    /// Tells the window what the button offers, where that changed since
    /// it was told last: after each look, a press, and a change of what
    /// the window holds unsaved.
    pub fn tell_restart_now(&self) {
        // The app is asked without a lock others take.
        let unsaved_text = self.host.holds_unsaved_text();
        let changed = {
            let mut watch = self.watch();
            let now = Self::button_of(&watch, unsaved_text);
            (watch.told_button != now).then(|| {
                watch.told_button = now.clone();
                now
            })
        };
        if let Some(now) = changed {
            self.host.restart_now_changed(&now);
        }
    }

    /// What the person's restart waits for, of `busy`.
    fn waits_for(&self, busy: Busy) -> Vec<WaitsFor> {
        let mut waits_for = Vec::new();
        if busy.dictation {
            waits_for.push(if self.gate.dictation_runs() {
                WaitsFor::Dictation
            } else {
                WaitsFor::Work
            });
        }
        for (runs, kind) in [
            (busy.context_keys, WaitsFor::ContextKeys),
            (busy.typed_keys, WaitsFor::TypedKeys),
            (busy.clipboard, WaitsFor::Clipboard),
            (busy.download, WaitsFor::Download),
            (busy.copy, WaitsFor::Copy),
            (busy.notice, WaitsFor::Notice),
            (busy.update, WaitsFor::Update),
            (busy.history_clear, WaitsFor::HistoryClear),
        ] {
            if runs {
                waits_for.push(kind);
            }
        }
        waits_for
    }

    /// The app ends, as `ending` says: no look restarts from now on. Where
    /// a restart had begun and this end isn't its own (a Quit, a signal,
    /// also one in the moment the restart asked for its end), the starter
    /// is told to start nothing, so DanyWhere doesn't come back after a
    /// Quit ([`AppEnd::StopStarter`]); the host does that. The restart's own
    /// end, heard after the restart was given up, isn't to happen
    /// ([`AppEnd::KeepRunning`]): the app runs on, and nothing ends.
    ///
    /// Takes no lock a look holds while it asks the disk or the app, so a
    /// Quit never waits for a look.
    pub fn app_ends(&self, ending: Ending) -> AppEnd {
        let mut watch = self.watch();
        match ending {
            Ending::OwnRestart if watch.restarting.is_none() && !watch.ending => {
                AppEnd::KeepRunning
            }
            Ending::OwnRestart if watch.ending && !watch.own_end_heard => {
                // Another end came first and told the starter to stop.
                AppEnd::NoRestart
            }
            Ending::OwnRestart => {
                watch.ending = true;
                watch.own_end_heard = watch.restarting.is_some();
                if watch.own_end_heard {
                    AppEnd::Restarts
                } else {
                    AppEnd::NoRestart
                }
            }
            Ending::Person | Ending::Signal | Ending::Other => {
                let first = !watch.ending;
                watch.ending = true;
                match watch.restarting {
                    None => AppEnd::NoRestart,
                    // `RunEvent::Exit` after the restart's own end.
                    Some(_) if ending != Ending::Person && watch.own_end_heard => AppEnd::Restarts,
                    Some(_) if first || ending == Ending::Person => AppEnd::StopStarter,
                    Some(_) => AppEnd::NoRestart,
                }
            }
        }
    }

    /// One look at `now`: restarts where another version settled on disk
    /// and nothing runs; the window then hears what its button offers.
    pub fn look(&self, now: Instant) -> Step {
        let step = self.look_once(now);
        self.tell_restart_now();
        step
    }

    fn look_once(&self, now: Instant) -> Step {
        let _looking = self.looking.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(step) = self.restarting(now) {
            return step;
        }
        if self.watch().ending {
            return Step::Nothing;
        }
        // The disk is asked without a lock others take.
        let on_disk = self.disk.look();
        let mut watch = self.watch();
        watch.seen = on_disk.version().map(str::to_owned);
        let (version, files) = match on_disk {
            OnDisk::NotWhole => {
                // In the middle of a replacement, or removed: wait, and
                // look again from the beginning once it is whole. Nothing
                // waits meanwhile, and nothing is told: a version refused
                // is told again once it lies there whole.
                watch.candidate = None;
                return self.untell(watch);
            }
            OnDisk::Whole { version, .. } if same_version(&version, &self.running) => {
                // Back at the running version: what was given up before
                // counts no more, and a version that comes anew is tried
                // anew.
                watch.candidate = None;
                watch.given_up = None;
                watch.given_up_for_good.clear();
                return self.untell(watch);
            }
            OnDisk::Whole { version, files } => (version, files),
        };
        let by_note = watch
            .refused_by_note
            .as_deref()
            .is_some_and(|refused| same_version(refused, &version));
        let for_good = watch
            .given_up_for_good
            .iter()
            .any(|refused| same_version(refused, &version));
        if by_note || for_good {
            watch.asked = None;
            // The person is told while that version lies there: they quit
            // and open DanyWhere, where its restarts were given up; for one
            // its note refuses nothing was ever said.
            let told = Told::NotRestarting(version.clone());
            if for_good {
                if watch.told.as_ref() != Some(&told) {
                    watch.told = Some(told);
                    drop(watch);
                    self.host.not_restarting(&version);
                }
            } else if watch.told.is_some() {
                watch.told = None;
                drop(watch);
                self.host.waiting(None);
            }
            return Step::Refused(version);
        }
        if matches!(watch.told, Some(Told::NotRestarting(_))) {
            // Another version lies there now, one tried: the word that a
            // refused one doesn't restart is over.
            watch.told = None;
            // Told without the lock: a listener may ask the main thread,
            // which reads what the last look found.
            drop(watch);
            self.host.waiting(None);
            watch = self.watch();
        }
        let since = match &watch.candidate {
            Some((seen, seen_files, since)) if *seen == version && *seen_files == files => *since,
            _ => {
                watch.candidate = Some((version.clone(), files, now));
                now
            }
        };
        if now.saturating_duration_since(since) < SETTLED_AFTER
            || watch.not_before.is_some_and(|not_before| now < not_before)
        {
            return Step::Settling(version);
        }
        // The person asked for the restart in the window: it holds nothing
        // up (`asked`).
        let asked = watch.asked.is_some();
        drop(watch);
        // The app is asked without a lock others take.
        let busy = self.busy_unless_asked(asked);
        if busy.any() {
            return self.waits(version, busy);
        }
        // The window takes nothing more from here on: off the screen and
        // asked whether it holds text typed, then what runs looked at once
        // more, so a key typed in the last moment keeps the restart off
        // rather than goes with it. New starts still go while it is asked:
        // a press then starts its dictation, and the restart waits for it.
        // Where the person asked for it there, they agreed to lose what it
        // holds typed, which the button named, and the window stays as it
        // is until the app ends; only a field that saves as it is left is
        // left first.
        let shut = if asked {
            self.host.save_fields();
            WindowShut::default()
        } else {
            self.host.shut_window()
        };
        let mut busy = self.busy_unless_asked(asked);
        busy.window |= !asked && (shut.unsaved_or_unknown || self.host.window_used_since(now));
        if busy.any() {
            self.give_window_back(shut);
            return self.waits(version, busy);
        }
        // Starts held off in one step against a start, then looked at once
        // more: a piece, a download or a use of the window may have begun
        // meanwhile. The gate takes and lets go of this restart's hold only.
        if !self.gate.hold_if_idle() {
            self.give_window_back(shut);
            let busy = Busy {
                dictation: true,
                ..busy
            };
            return self.waits(version, busy);
        }
        let mut busy = self.busy_unless_asked(asked);
        busy.window |= !asked && self.host.window_used_since(now);
        if busy.any() {
            self.give_window_back(shut);
            self.gate.release();
            return self.waits(version, busy);
        }
        // A word to stop left by an earlier restart goes before this one
        // begins: from here on, a Quit's word counts.
        self.host.forget_stop();
        {
            // Decided against a Quit in one step: one that came first ends
            // the app, and this restart lets go of its hold.
            let mut watch = self.watch();
            if watch.ending {
                drop(watch);
                self.gate.release();
                return Step::Nothing;
            }
            watch.restarting = Some(now);
            watch.window_shut = Some(shut);
        }
        // The window hears of it before the app ends.
        self.tell_restart_now();
        log::info!(
            "Package: {version} replaced {} on disk; DanyWhere starts again as it",
            self.running
        );
        self.host.keep_note(Some(&RestartNote {
            from: self.running.clone(),
            to: version.clone(),
        }));
        let started = self.host.start_restarter(asked);
        if self.watch().ending {
            // A Quit while the starter started told it to stop
            // ([`Replaced::app_ends`]); the app ends by that Quit.
            return Step::Restarts(version);
        }
        if !started {
            // Nothing would start the new version once this process ended:
            // no end, and tried again later. No starter runs to be told.
            self.give_up(&version, "its starter didn't start", false);
            self.watch().not_before = Some(now + RESTART_GIVEN_UP_AFTER);
            return Step::Nothing;
        }
        self.host.exit();
        Step::Restarts(version)
    }

    /// Undoes what the restart as `version` did, for `why`: its starter,
    /// where one runs (`starter`), is told to start nothing, its note goes,
    /// the window it took off the screen comes back and new starts go
    /// again; the package settles anew. An end of the app it asked for,
    /// heard later, doesn't happen ([`AppEnd::KeepRunning`]).
    fn give_up(&self, version: &str, why: &str, starter: bool) {
        let (shut, for_good) = {
            let mut watch = self.watch();
            watch.restarting = None;
            watch.candidate = None;
            // The person's ask was for this restart: the next one waits for
            // the window again, until they press once more.
            watch.asked = None;
            let tries = match &watch.given_up {
                Some((given_up, tries)) if same_version(given_up, version) => tries + 1,
                _ => 1,
            };
            watch.given_up = Some((version.to_string(), tries));
            let for_good = tries >= RESTART_TRIES_AT_MOST;
            if for_good {
                watch.given_up_for_good.push(version.to_string());
                watch.told = Some(Told::NotRestarting(version.to_string()));
            }
            (watch.window_shut.take(), for_good)
        };
        if for_good {
            log::warn!(
                "Package: the restart as {version} is given up ({why}), {RESTART_TRIES_AT_MOST} times in a row; not tried again"
            );
        } else {
            log::warn!("Package: the restart as {version} is given up ({why}); tried again later");
        }
        if starter {
            self.host.stop_starter();
        }
        self.host.keep_note(None);
        if let Some(shut) = shut {
            self.give_window_back(shut);
        }
        self.gate.release();
        if for_good {
            self.host.not_restarting(version);
        }
    }

    /// Shows the settings window again where the restart took it off the
    /// screen, with the focus only where it had it and no dictation runs
    /// (one that began while the window was asked has its application in
    /// front, which keeps the keys, and so has one that "Paste Last
    /// Transcript" inserts into; a History job takes no application's
    /// place): never a window that wasn't
    /// on the screen.
    fn give_window_back(&self, shut: WindowShut) {
        if shut.was_shown {
            self.host
                .reopen_window(shut.had_focus && !self.gate.text_goes_in());
        }
    }

    /// Ends what the person was told, as nothing waits now.
    fn untell(&self, mut watch: MutexGuard<'_, Watch>) -> Step {
        let told = watch.told.take();
        watch.asked = None;
        drop(watch);
        if told.is_some() {
            self.host.waiting(None);
        }
        Step::Nothing
    }

    /// While a restart is under way: what it is, or, once it took longer
    /// than [`RESTART_GIVEN_UP_AFTER`] without the app hearing of an end,
    /// nothing: it is given up ([`Replaced::give_up`]).
    fn restarting(&self, now: Instant) -> Option<Step> {
        let watch = self.watch();
        let began = watch.restarting?;
        let version = watch
            .candidate
            .as_ref()
            .map(|c| c.0.clone())
            .unwrap_or_default();
        if watch.ending || now.saturating_duration_since(began) < RESTART_GIVEN_UP_AFTER {
            return Some(Step::Restarts(version));
        }
        drop(watch);
        self.give_up(
            &version,
            &format!(
                "the app didn't end within {}s",
                RESTART_GIVEN_UP_AFTER.as_secs()
            ),
            true,
        );
        None
    }

    fn busy(&self) -> Busy {
        Busy {
            dictation: !self.gate.idle(),
            ..self.host.busy()
        }
    }

    /// What runs; where the person asked for the restart, without the
    /// window they asked in.
    fn busy_unless_asked(&self, asked: bool) -> Busy {
        let busy = self.busy();
        Busy {
            window: busy.window && !asked,
            ..busy
        }
    }

    fn waits(&self, version: String, busy: Busy) -> Step {
        let waits_for = self.waits_for(busy);
        let tell = {
            let mut watch = self.watch();
            if let Some(asked) = watch.asked.as_mut() {
                *asked = waits_for;
            }
            let told = Told::Waiting(version.clone());
            let tell = watch.told.as_ref() != Some(&told);
            if tell {
                watch.told = Some(told);
            }
            tell
        };
        if tell {
            log::info!(
                "Package: {version} replaced {} on disk; the restart waits ({busy:?})",
                self.running
            );
            self.host.waiting(Some(&version));
        }
        Step::Waits { version, busy }
    }
}

#[cfg(test)]
mod tests;

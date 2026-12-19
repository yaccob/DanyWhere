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
//! and no text typed in it unsaved ([`WindowUse`]), no download. Once it
//! is decided, the window is taken off the screen and what runs looked at
//! once more, so nothing typed in the last moment goes with the restart. Collected
//! pieces, text and context alike, don't hold it up: their file keeps them
//! across the restart. Until then the person is told that the new version
//! waits ([`ReplacedHost::waiting`]). Once the app ends (a Quit, a signal,
//! [`Replaced::app_ends`]) nothing restarts any more, and a starter already
//! started is told to start nothing. A restart that doesn't end the app
//! within [`RESTART_GIVEN_UP_AFTER`] is given up and tried again later.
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

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::install::StartsGate;
use super::version::Version;

/// How often the package on disk is looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(30);

/// How often it is looked at while another version is there and something
/// still runs: the restart follows the end of a dictation within this.
pub const LOOK_WHILE_WAITING: Duration = Duration::from_secs(5);

/// How long another version has to lie on disk, whole and the same at
/// every look, before it counts: a package manager replaces its files one
/// after the other (dpkg renames them in a run, Homebrew moves the bundle
/// away and the new one in), and a look in between finds them mixed.
pub const SETTLED_AFTER: Duration = Duration::from_secs(20);

/// How long a restart that began may take to end this process: one that
/// hasn't by then (the app's end hung, or the starter didn't start it)
/// is given up, its hold of new starts let go of, and tried again from the
/// beginning later. Beyond the starters' own waits: Linux's waits 60 s,
/// asks the process to end and ends it 10 s later; macOS's starts the new
/// version after 60 s and looks 18 s at most for it.
pub const RESTART_GIVEN_UP_AFTER: Duration = Duration::from_secs(120);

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
    /// The settings window is in use or holds text typed and not saved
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
    }
}

/// The settings window as the system shows it now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowLook {
    /// Shown: not hidden (closed to the tray).
    pub shown: bool,
    /// Minimized to the Dock or the taskbar. Linux on Wayland never says
    /// so (GTK learns nothing of it there): a minimized window counts as
    /// shown, and holds the restart up only as long as a shown one does.
    pub minimized: bool,
}

/// Whether the settings window holds the restart up: while it holds text
/// typed and not saved (told by the window at each change, `unsaved`),
/// however it shows, since only the window keeps that text and a restart
/// would take it; else while somebody works in it: it is shown, not
/// minimized, and was used less than [`WINDOW_LEFT_AFTER`] ago: a key, a
/// click or a scroll in it (told by the window, at most every
/// [`WINDOW_USE_TOLD_EVERY`]), or the person opening it (the tray, the
/// Dock, a second start) ([`WindowSignal`]). Its focus is no use: DanyWhere
/// shows and focuses the window itself at a start that asks for a
/// permission or offers something, also one started hidden, while nobody
/// may be at the computer. A window shown and left alone, focused or not,
/// doesn't hold the restart up for longer; the restart comes back without
/// a window, as it started.
#[derive(Debug, Default)]
pub struct WindowUse(Mutex<WindowState>);

#[derive(Debug, Default)]
struct WindowState {
    last_used: Option<Instant>,
    unsaved: bool,
}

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

    /// The window was used at `now`.
    pub fn used(&self, now: Instant) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.last_used.is_none_or(|last| last < now) {
            state.last_used = Some(now);
        }
    }

    /// Whether the window holds text typed and not saved.
    pub fn unsaved(&self, unsaved: bool) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unsaved = unsaved;
    }

    /// The window's page was loaded anew (a reload, a web process that
    /// crashed and was loaded again) or the window is gone: whatever was
    /// typed there is gone with it, and holds nothing up any more.
    pub fn page_gone(&self) {
        self.unsaved(false);
    }

    /// Whether the window looked at as `look` is in use at `now`.
    pub fn in_use(&self, look: WindowLook, now: Instant) -> bool {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.unsaved {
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
    /// that nothing waits any more (`None`); told at each change only.
    fn waiting(&self, version: Option<&str>);
    /// Keeps the note on disk, or lets it go.
    fn keep_note(&self, note: Option<&RestartNote>);
    /// Takes the settings window off the screen where it shows, so nothing
    /// more can be typed into it, and waits a moment for what it still
    /// tells ([`WindowUse::unsaved`]); whether it showed.
    fn shut_window(&self) -> bool;
    /// Shows the settings window again, after [`ReplacedHost::shut_window`]
    /// took it off for a restart that doesn't come.
    fn reopen_window(&self);
    /// Lets go of a word to a starter to start nothing that an earlier
    /// restart left ([`ReplacedHost::stop_starter`]).
    fn forget_stop(&self);
    /// Starts the program that waits for this process to end and then
    /// starts the package on disk, hidden; whether it started.
    fn start_restarter(&self) -> bool;
    /// Tells a starter that runs, or one about to start, to start nothing:
    /// the person quit, or the restart was given up.
    fn stop_starter(&self);
    /// Ends this process for the restart: through the starter where it
    /// started (`restarter_started`), else as the system restarts.
    fn exit(&self, restarter_started: bool);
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
        None => notices::clear_matching(
            app,
            NoticeSource::Replaced,
            Some(NoticeCode::PackageReplaced),
        ),
    }
}

/// What a look came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The running version is on disk, or nothing whole.
    Nothing,
    /// Another version lies there, not long enough yet.
    Settling(String),
    /// Another version lies there whose restart brought this one back
    /// before: never again.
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
            Self::Waits { .. } => LOOK_WHILE_WAITING,
            Self::Nothing | Self::Refused(_) | Self::Restarts(_) => LOOK_EVERY,
        }
    }
}

fn same_version(a: &str, b: &str) -> bool {
    match (Version::parse(a), Version::parse(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a.trim() == b.trim(),
    }
}

struct Watch {
    /// Another version seen with the state of its files, and since when
    /// neither changed.
    candidate: Option<(String, u64, Instant)>,
    /// The version the person was told waits.
    told: Option<String>,
    /// The version whose restart brought this one back.
    refused: Option<String>,
    /// The restart began, at that moment: nothing more until it is given
    /// up ([`RESTART_GIVEN_UP_AFTER`]).
    restarting: Option<Instant>,
    /// The restart ends the app itself from now on: an end of the app
    /// that isn't a person's is its own.
    own_exit: bool,
    /// The app ends: no restart any more.
    ending: bool,
    /// The version of the whole package the last look found.
    seen: Option<String>,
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
        let refused = match note {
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
                refused,
                restarting: None,
                own_exit: false,
                ending: false,
                seen: None,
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

    /// The app ends: no look restarts from now on. `by_person`: the
    /// person's own Quit (the tray's), else an end the app hears of (the
    /// system's ⌘Q, a signal, or the restart's own end, which it can't tell
    /// apart). Where a restart had begun and this end isn't its own, the
    /// starter is told to start nothing, so DanyWhere doesn't come back
    /// after a Quit ([`AppEnd::StopStarter`]); the host does that.
    ///
    /// Takes no lock a look holds while it asks the disk or the app, so a
    /// Quit never waits for a look.
    pub fn app_ends(&self, by_person: bool) -> AppEnd {
        let mut watch = self.watch();
        watch.ending = true;
        match watch.restarting {
            None => AppEnd::NoRestart,
            Some(_) if by_person || !watch.own_exit => AppEnd::StopStarter,
            Some(_) => AppEnd::Restarts,
        }
    }

    /// One look at `now`: restarts where another version settled on disk
    /// and nothing runs.
    pub fn look(&self, now: Instant) -> Step {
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
                // waits meanwhile.
                watch.candidate = None;
                let told = watch.told.take();
                drop(watch);
                if told.is_some() {
                    self.host.waiting(None);
                }
                return Step::Nothing;
            }
            OnDisk::Whole { version, .. } if same_version(&version, &self.running) => {
                watch.candidate = None;
                let told = watch.told.take();
                drop(watch);
                if told.is_some() {
                    self.host.waiting(None);
                }
                return Step::Nothing;
            }
            OnDisk::Whole { version, files } => (version, files),
        };
        if watch
            .refused
            .as_deref()
            .is_some_and(|refused| same_version(refused, &version))
        {
            return Step::Refused(version);
        }
        let since = match &watch.candidate {
            Some((seen, seen_files, since)) if *seen == version && *seen_files == files => *since,
            _ => {
                watch.candidate = Some((version.clone(), files, now));
                now
            }
        };
        if now.saturating_duration_since(since) < SETTLED_AFTER {
            return Step::Settling(version);
        }
        drop(watch);
        // The app is asked without a lock others take.
        let busy = self.busy();
        if busy.any() {
            return self.waits(version, busy);
        }
        // Starts held off in one step against a start, then looked at once
        // more: a piece or a download may have begun meanwhile. The gate
        // takes and lets go of this restart's hold only.
        if !self.gate.hold_if_idle() {
            let busy = Busy {
                dictation: true,
                ..busy
            };
            return self.waits(version, busy);
        }
        let busy = self.busy();
        if busy.any() {
            self.gate.release();
            return self.waits(version, busy);
        }
        // The window takes nothing more from here on: off the screen, then
        // what runs looked at once more, so a key typed in the last moment
        // keeps the restart off rather than goes with it.
        let shut = self.host.shut_window();
        let busy = self.busy();
        if busy.any() {
            if shut {
                self.host.reopen_window();
            }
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
        }
        log::info!(
            "Package: {version} replaced {} on disk; DanyWhere starts again as it",
            self.running
        );
        self.host.keep_note(Some(&RestartNote {
            from: self.running.clone(),
            to: version.clone(),
        }));
        let started = self.host.start_restarter();
        {
            // A Quit while the starter started told it to stop
            // ([`Replaced::app_ends`]); the app ends by that Quit.
            let mut watch = self.watch();
            if watch.ending {
                return Step::Restarts(version);
            }
            watch.own_exit = true;
        }
        self.host.exit(started);
        Step::Restarts(version)
    }

    /// While a restart is under way: what it is, or, once it took longer
    /// than [`RESTART_GIVEN_UP_AFTER`] without ending the app, nothing: it
    /// is given up, new starts go again, its starter is told to start
    /// nothing and its note goes, and the package settles anew.
    fn restarting(&self, now: Instant) -> Option<Step> {
        let mut watch = self.watch();
        let began = watch.restarting?;
        let version = watch
            .candidate
            .as_ref()
            .map(|c| c.0.clone())
            .unwrap_or_default();
        if watch.ending || now.saturating_duration_since(began) < RESTART_GIVEN_UP_AFTER {
            return Some(Step::Restarts(version));
        }
        watch.restarting = None;
        watch.own_exit = false;
        watch.candidate = None;
        drop(watch);
        log::warn!(
            "Package: the restart as {version} didn't end the app within {}s; given up, tried again later",
            RESTART_GIVEN_UP_AFTER.as_secs()
        );
        self.host.stop_starter();
        self.host.keep_note(None);
        self.gate.release();
        None
    }

    fn busy(&self) -> Busy {
        Busy {
            dictation: !self.gate.idle(),
            ..self.host.busy()
        }
    }

    fn waits(&self, version: String, busy: Busy) -> Step {
        let tell = {
            let mut watch = self.watch();
            let tell = watch.told.as_deref() != Some(version.as_str());
            if tell {
                watch.told = Some(version.clone());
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

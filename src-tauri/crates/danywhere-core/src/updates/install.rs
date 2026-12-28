//! DanyWhere: loading an update and installing it, as two steps.
//!
//! Loading runs on a thread of its own while the person goes on dictating;
//! what it has got so far is asked for at any time ([`UpdateInstaller::now`])
//! and told at each change ([`LoadSink`]), so a window opened again finds it.
//! Installing waits for the end of a dictation and of the work beside it
//! (History's jobs, a file being saved, "Paste Last Transcript",
//! [`AppWork`]): it begins only while none is at work, and the restart
//! after it too. Where installing ends the process itself (Windows, whose
//! installer replaces the running program), dictations are held off from
//! the moment it begins ([`StartsGate::hold_if_idle`]); elsewhere a
//! dictation that begins while the files are replaced goes on, and the
//! restart waits for its end. Between holding and the process's end a start
//! is refused and the person told why; nothing recorded is lost, as no
//! recording began.
//!
//! "At the next start" ([`InstallWhen::AtQuit`]) keeps the loaded version
//! and installs it when the person quits DanyWhere ([`UpdateInstaller::at_quit`]),
//! new starts held off from that moment; a Quit while it installs waits for
//! its end. The wish is kept on disk ([`QuitWish`]), so a shutdown or a crash
//! doesn't lose it: the next start installs it first ([`at_start`]).
//!
//! Only one runs at a time: every way to ask (two clicks, two windows, the
//! menu) goes through the one installer, and what arrives while it works
//! only changes when it installs. The version waiting is always the one the
//! state shows: a new look lets a package loaded before go. A failure leaves
//! the installed version as it is and says why ([`InstallFailure`]); asking
//! again begins anew.
//!
//! The updater itself is a port ([`UpdatePackage`]): the app's is Tauri's
//! updater plugin, tests use a made-up one.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

mod at_start;
mod work;

pub use at_start::{at_start, install_at_start, AtStart, QuitWish};
pub use work::{AppWork, WorkGuard};

/// When a loaded update is installed.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum InstallWhen {
    /// As soon as no dictation is at work, then DanyWhere starts again.
    AfterDictation,
    /// When the person quits DanyWhere; the next start is the new version.
    AtQuit,
}

/// Why loading or installing an update failed, in the reasons a person can
/// act on. The window says each in the words it has for a failed look
/// (`footer.updateFailureReason.*`).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum InstallFailure {
    /// No connection to the server, or it broke off.
    Offline,
    /// The connection stayed open, but nothing more came over it for
    /// longer than a working line ever stays silent: nothing was
    /// installed, and a new try loads it again.
    Stalled,
    /// The server answered with an error or something that isn't an update.
    Server,
    /// The update names no package for this system.
    Platform,
    /// The package's signature doesn't match: it isn't installed.
    Signature,
    /// The system asked for the password and it was refused or the
    /// question was closed.
    PasswordRefused,
    /// The system's package installer (dpkg, rpm) didn't install it: the
    /// password wasn't given, or the installer failed with it.
    PackageInstaller,
    /// The disk is full.
    DiskFull,
    /// Anything else; the detail says what.
    Other,
}

/// A failure with what the updater said, for the log and the sentence of
/// [`InstallFailure::Other`]; never a text of the person's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: InstallFailure,
    pub detail: String,
}

impl Failure {
    pub fn new(reason: InstallFailure, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}

/// How far loading and installing are, for the window and the tray.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateLoad {
    /// Nothing asked yet, or the last look found nothing newer.
    #[default]
    Idle,
    /// The updater asks which version is the newest; what it finds is
    /// installed `when`.
    Looking { when: InstallWhen },
    /// The package of `version` comes in: `received_kb` so far, `percent`
    /// where the server said its size. `when` it is installed may still
    /// change while it loads.
    Loading {
        version: String,
        received_kb: u32,
        percent: Option<u8>,
        when: InstallWhen,
    },
    /// The package of `version` is here and checked; with
    /// [`InstallWhen::AtQuit`] it waits for the person's Quit.
    /// `failed_before`: why the last try to install it, at a Quit or a
    /// start, didn't.
    Loaded {
        version: String,
        when: InstallWhen,
        failed_before: Option<InstallFailure>,
    },
    /// It waits for the dictation at work to end: before installing, or
    /// (`installed`) before the restart.
    WaitingForDictation { version: String, installed: bool },
    /// The new version's files take the old one's place; with
    /// [`InstallWhen::AtQuit`] DanyWhere quits after it.
    Installing { version: String, when: InstallWhen },
    /// DanyWhere ends and starts again as `version`, or, with
    /// [`InstallWhen::AtQuit`], quits with it installed.
    Restarting { version: String, when: InstallWhen },
    /// The newest version is `found`, not `shown`, the one whose notes the
    /// person read before asking: nothing was loaded, so that the window
    /// shows what `found` brings before anything else is installed.
    NewerThanShown { shown: String, found: String },
    /// Loading or installing failed; the installed version runs on.
    Failed {
        version: Option<String>,
        reason: InstallFailure,
        detail: String,
    },
}

impl UpdateLoad {
    /// Something runs that a second ask must not start again.
    pub fn under_way(&self) -> bool {
        matches!(
            self,
            Self::Looking { .. }
                | Self::Loading { .. }
                | Self::WaitingForDictation { .. }
                | Self::Installing { .. }
                | Self::Restarting { .. }
        )
    }
}

/// The updater as the installer needs it. Its calls block and run on the
/// installer's thread, or on the thread that quits.
pub trait UpdatePackage: Send + Sync + 'static {
    /// The newest version, where it is newer than the installed one.
    fn find(&self) -> Result<Option<String>, Failure>;
    /// Loads and checks the package of `version`, the one `find` named
    /// last, telling `progress` the bytes received and the size where it
    /// is known. A package kept from before that passes the check isn't
    /// loaded again.
    fn load(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), Failure>;
    /// Installs the package loaded last; it stays loaded where that fails.
    /// Where installing ends the process ([`Self::install_ends_process`]),
    /// `restart_after` says whether the installer starts the new version.
    fn install(&self, restart_after: bool) -> Result<(), Failure>;
    /// Installing ends this process itself (Windows), so no dictation may
    /// begin from the moment it begins.
    fn install_ends_process(&self) -> bool;
    /// Has every window save what is typed in the field with the cursor, as
    /// a Quit does (`crate::quit`), and waits for it, a few seconds at most:
    /// the process ends next, and a window that isn't in front hears of
    /// nothing that would have it save.
    fn save_fields(&self);
    /// Ends DanyWhere and starts the installed version.
    fn restart(&self);
    /// The version of the whole package on disk now, where it can be read
    /// and another way (Homebrew, apt, dnf) may replace it while
    /// DanyWhere runs (`updates::replaced`); `None` where it can't.
    fn version_on_disk(&self) -> Option<String> {
        None
    }
    /// Keeps `wish` on disk beside the package loaded last, so that it
    /// outlives a shutdown or a crash; `None` lets it go (the package stays
    /// until a newer one or the next start's tidying takes it).
    fn remember(&self, wish: Option<&QuitWish>);
}

/// The dictations, as far as the installer has to keep out of their way.
pub trait StartsGate: Send + Sync + 'static {
    /// No dictation and no work beside it is at work.
    fn idle(&self) -> bool;
    /// A dictation runs: from its start to its text sent, not the work
    /// beside it (a History job, "Paste Last").
    fn dictation_runs(&self) -> bool {
        !self.idle()
    }
    /// A text goes into the application in front, or may any moment: a
    /// dictation runs, or work beside it that inserts ("Paste Last
    /// Transcript"). The focus then belongs to that application.
    fn text_goes_in(&self) -> bool {
        self.dictation_runs()
    }
    /// Holds every new start off, where nothing is at work: checked and
    /// held in one step against a start; whether it holds now.
    fn hold_if_idle(&self) -> bool;
    /// Holds every new start off, whatever runs (the person quits).
    fn hold(&self);
    /// Lets starts begin again.
    fn release(&self);
}

/// The gate the app hands the installer: the coordinator's phase, held
/// through its board, History's jobs (transcribing or post-processing an
/// entry again, a transcribed file), and the work beside them
/// ([`AppWork`]), which a restart would cut off too.
pub struct DictationGate<J> {
    board: crate::transcription_coordinator::PhaseBoard,
    work: AppWork,
    jobs_at_work: J,
    /// Whose holds this gate takes and lets go of: the update's out of
    /// the box ([`Self::held_as`]).
    holder: crate::transcription_coordinator::StartsHolder,
}

impl<J: Fn() -> bool + Send + Sync + 'static> DictationGate<J> {
    pub fn new(
        board: crate::transcription_coordinator::PhaseBoard,
        work: AppWork,
        jobs_at_work: J,
    ) -> Self {
        Self {
            board,
            work,
            jobs_at_work,
            holder: crate::transcription_coordinator::StartsHolder::Update,
        }
    }

    /// The same gate taking and letting go of `holder`'s holds only, so
    /// that its release never lets go of another's hold (the Quit's while
    /// a replaced package's restart looks).
    pub fn held_as(mut self, holder: crate::transcription_coordinator::StartsHolder) -> Self {
        self.holder = holder;
        self
    }
}

impl<J: Fn() -> bool + Send + Sync + 'static> StartsGate for DictationGate<J> {
    fn idle(&self) -> bool {
        self.board.now() == crate::transcription_coordinator::DictationPhase::Idle
            && !(self.jobs_at_work)()
            && !self.work.at_work()
    }

    fn dictation_runs(&self) -> bool {
        self.board.now() != crate::transcription_coordinator::DictationPhase::Idle
    }

    fn text_goes_in(&self) -> bool {
        self.dictation_runs() || self.work.at_work()
    }

    fn hold_if_idle(&self) -> bool {
        // Work first: once held, no job can be queued, so a queue found
        // empty stays empty.
        if !self.work.hold_if_idle_as(self.holder) {
            return false;
        }
        if (self.jobs_at_work)() || !self.board.hold_starts_if_idle_as(self.holder) {
            self.work.release_as(self.holder);
            return false;
        }
        true
    }

    fn hold(&self) {
        self.work.hold_as(self.holder);
        self.board.hold_starts_as(self.holder);
    }

    fn release(&self) {
        self.board.release_starts_as(self.holder);
        self.work.release_as(self.holder);
    }
}

/// Who is told of each change ([`UpdateLoad`]): the windows and the tray.
pub trait LoadSink: Send + Sync + 'static {
    fn changed(&self, load: &UpdateLoad);
}

/// What came of an ask to load ([`UpdateInstaller::begin`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begun {
    /// A look and the loading began, or the installing of the package
    /// that is here.
    Started,
    /// One is under way, or the package waits already as asked; the ask
    /// only changed when it installs.
    AlreadyUnderWay,
    /// DanyWhere quits: nothing begins any more.
    Quitting,
}

/// How often a wait for a dictation's end looks again by itself, beside
/// being told ([`UpdateInstaller::dictation_ended`]).
pub const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// How long a Quit waits for an install under way (the system's password
/// question may be open) before it gives up and quits all the same.
pub const QUIT_WAITS_AT_MOST: Duration = Duration::from_secs(10 * 60);

struct State {
    load: UpdateLoad,
    /// When the person wants it installed, as asked last.
    when: InstallWhen,
    /// The version whose package is here and not installed yet.
    loaded: Option<String>,
    /// Why the last try to install `loaded` failed, at a Quit or a start.
    failed_before: Option<InstallFailure>,
    /// Bumped by each ask that starts anew, so an old run's late steps
    /// change nothing.
    run: u64,
    /// The person quits: nothing restarts or begins any more.
    quitting: bool,
}

struct Inner {
    package: Box<dyn UpdatePackage>,
    gate: Box<dyn StartsGate>,
    sink: Box<dyn LoadSink>,
    state: Mutex<State>,
    /// Told at each change of the state and at a dictation's end.
    changed: Condvar,
}

/// Loads and installs updates, one at a time. One per app; a clone is the
/// same installer.
#[derive(Clone)]
pub struct UpdateInstaller(Arc<Inner>);

impl UpdateInstaller {
    pub fn new(package: impl UpdatePackage, gate: impl StartsGate, sink: impl LoadSink) -> Self {
        Self(Arc::new(Inner {
            package: Box::new(package),
            gate: Box::new(gate),
            sink: Box::new(sink),
            state: Mutex::new(State {
                load: UpdateLoad::Idle,
                when: InstallWhen::AfterDictation,
                loaded: None,
                failed_before: None,
                run: 0,
                quitting: false,
            }),
            changed: Condvar::new(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How far it is now.
    pub fn now(&self) -> UpdateLoad {
        self.state().load.clone()
    }

    /// Whether the person quits ([`UpdateInstaller::at_quit`] was asked):
    /// starts held from then on end with the app, never with a restart.
    pub fn quitting(&self) -> bool {
        self.state().quitting
    }

    /// Under the lock, for run `run` alone: `step` changes the state and
    /// says the load to show; told after the lock is let go. Whether the
    /// run was still the newest.
    fn change(&self, run: u64, step: impl FnOnce(&mut State) -> Option<UpdateLoad>) -> bool {
        let told = {
            let mut state = self.state();
            if state.run != run {
                return false;
            }
            match step(&mut state) {
                Some(load) if load != state.load => {
                    state.load = load.clone();
                    Some(load)
                }
                _ => None,
            }
        };
        self.0.changed.notify_all();
        if let Some(load) = told {
            self.0.sink.changed(&load);
        }
        true
    }

    /// Sets `load` for run `run`, unless a newer run began; whether it was
    /// set.
    fn set(&self, run: u64, load: UpdateLoad) -> bool {
        self.change(run, |_| Some(load))
    }

    /// A version that waits for the start that follows a Quit, found at
    /// this start ([`AtStart::WaitAsLoaded`]): shown as loaded, installed at
    /// the Quit or by a click.
    pub fn restore(&self, wish: &QuitWish) {
        let run = {
            let mut state = self.state();
            state.run += 1;
            state.loaded = Some(wish.version.clone());
            state.when = InstallWhen::AtQuit;
            state.failed_before = wish.failed;
            state.run
        };
        self.set(
            run,
            UpdateLoad::Loaded {
                version: wish.version.clone(),
                when: InstallWhen::AtQuit,
                failed_before: wish.failed,
            },
        );
    }

    /// The wish kept on disk for the version waiting now.
    fn wish_of(state: &State) -> Option<QuitWish> {
        let version = state.loaded.clone()?;
        Some(QuitWish {
            version,
            failed: state.failed_before,
            tried_at_start: false,
        })
    }

    /// `version`, which is here, waits for the Quit from now on: the wish to
    /// keep and the state to tell, once the lock is let go of
    /// ([`Self::tell_kept`]).
    fn keep_for_quit(state: &mut State, version: String) -> (Option<QuitWish>, UpdateLoad) {
        let load = UpdateLoad::Loaded {
            version,
            when: InstallWhen::AtQuit,
            failed_before: state.failed_before,
        };
        state.load = load.clone();
        (Self::wish_of(state), load)
    }

    fn tell_kept(&self, (wish, load): (Option<QuitWish>, UpdateLoad)) {
        self.0.package.remember(wish.as_ref());
        self.0.sink.changed(&load);
    }

    /// The person asks to load the newest version and install it `when`,
    /// having read the notes up to `shown` (`None` where the ask doesn't
    /// come from them). One under way only takes the new `when`. A package
    /// that is here, of the version shown, is installed as it is, without
    /// the net; anything else (nothing yet, a failure, a package loaded for
    /// the Quit) looks again and lets what waited go, so a still newer
    /// version replaces it, and where the version found is another than
    /// `shown`, nothing is loaded and `NewerThanShown` says so.
    pub fn begin(&self, when: InstallWhen, shown: Option<String>) -> Begun {
        let (run, next, keep) = {
            let mut state = self.state();
            if state.quitting {
                return Begun::Quitting;
            }
            if state.load.under_way() {
                let was = state.when;
                state.when = when;
                // The windows hear what the loading leads to now. A wait for
                // the dictation before installing gives way to "at quit";
                // once installed, only the restart is left.
                let mut keep = None;
                let mut told = None;
                if let UpdateLoad::Looking { when: shown }
                | UpdateLoad::Loading { when: shown, .. } = &mut state.load
                {
                    if *shown != when {
                        *shown = when;
                        told = Some(state.load.clone());
                    }
                }
                if was != when && when == InstallWhen::AtQuit {
                    if let UpdateLoad::WaitingForDictation {
                        version,
                        installed: false,
                    } = &state.load
                    {
                        let version = version.clone();
                        keep = Some(Self::keep_for_quit(&mut state, version));
                    }
                }
                drop(state);
                self.0.changed.notify_all();
                if let Some(kept) = keep {
                    self.tell_kept(kept);
                }
                if let Some(load) = told {
                    self.0.sink.changed(&load);
                }
                return Begun::AlreadyUnderWay;
            }
            let here = state
                .loaded
                .clone()
                .filter(|loaded| shown.as_deref().is_none_or(|shown| shown == loaded));
            match (here, when) {
                // What is asked for waits already.
                (Some(loaded), InstallWhen::AtQuit) if shown.as_deref() == Some(&loaded) => {
                    state.when = when;
                    // Loaded to be installed at once, and asked for the Quit
                    // before that began: the installing sees `when` and
                    // leaves it, so the wish is kept here.
                    let kept = matches!(
                        state.load,
                        UpdateLoad::Loaded {
                            when: InstallWhen::AfterDictation,
                            ..
                        }
                    )
                    .then(|| Self::keep_for_quit(&mut state, loaded));
                    drop(state);
                    if let Some(kept) = kept {
                        self.tell_kept(kept);
                    }
                    return Begun::AlreadyUnderWay;
                }
                (Some(loaded), InstallWhen::AfterDictation) => {
                    state.when = when;
                    state.run += 1;
                    (state.run, Next::Install(loaded), None)
                }
                _ => {
                    state.when = when;
                    state.run += 1;
                    state.loaded = None;
                    state.failed_before = None;
                    state.load = UpdateLoad::Looking { when };
                    (
                        state.run,
                        Next::Look(shown.clone()),
                        Some(UpdateLoad::Looking { when }),
                    )
                }
            }
        };
        // What waited for the Quit doesn't any more: a look replaces it
        // by what it finds. A package installed now lets it go once
        // installing is over, as it may need what is kept beside it.
        if let Some(load) = keep {
            self.0.package.remember(None);
            self.0.changed.notify_all();
            self.0.sink.changed(&load);
        }
        let installer = self.clone();
        let spawned = std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || installer.guarded(run, next));
        if let Err(error) = spawned {
            log::error!("Updates: no thread to load on: {error}");
            self.set(
                run,
                UpdateLoad::Failed {
                    version: None,
                    reason: InstallFailure::Other,
                    detail: error.to_string(),
                },
            );
        }
        Begun::Started
    }

    /// Runs `next` for run `run`, and turns a panic in it into a failure
    /// that lets dictations go on, rather than a state that never ends.
    fn guarded(&self, run: u64, next: Next) {
        let step = AssertUnwindSafe(|| match next {
            Next::Look(shown) => self.look(run, shown),
            Next::Install(version) => self.install_after_dictation(run, version),
        });
        if catch_unwind(step).is_err() {
            log::error!("Updates: the installer's thread panicked; the installed version runs on");
            self.0.gate.release();
            self.change(run, |state| {
                state.loaded = None;
                Some(UpdateLoad::Failed {
                    version: None,
                    reason: InstallFailure::Other,
                    detail: "the installer stopped".into(),
                })
            });
        }
    }

    /// The dictation at work ended: a wait for it looks again at once.
    pub fn dictation_ended(&self) {
        let _state = self.state();
        self.0.changed.notify_all();
    }

    fn failed(&self, run: u64, version: Option<String>, failure: Failure) {
        log::warn!(
            "Updates: {:?} failed ({:?}): {}",
            version,
            failure.reason,
            failure.detail
        );
        self.set(
            run,
            UpdateLoad::Failed {
                version,
                reason: failure.reason,
                detail: failure.detail,
            },
        );
    }

    /// Looks for the newest version and loads it; then installs it after
    /// the dictation, or keeps it for the Quit.
    fn look(&self, run: u64, shown: Option<String>) {
        let version = match self.0.package.find() {
            Err(failure) => return self.failed(run, None, failure),
            Ok(None) => {
                log::info!("Updates: nothing newer to load");
                self.set(run, UpdateLoad::Idle);
                return;
            }
            Ok(Some(version)) => version,
        };
        if let Some(shown) = shown.filter(|shown| *shown != version) {
            log::info!(
                "Updates: {version} came out after {shown}, whose notes were read; not loaded"
            );
            self.set(
                run,
                UpdateLoad::NewerThanShown {
                    shown,
                    found: version,
                },
            );
            return;
        }
        // `when` as asked last: it may change at any time while it loads.
        let loading = |received_kb: u32, percent: Option<u8>| {
            self.change(run, |state| {
                Some(UpdateLoad::Loading {
                    version: version.clone(),
                    received_kb,
                    percent,
                    when: state.when,
                })
            })
        };
        if !loading(0, None) {
            return;
        }
        // Told once per percent, or per megabyte where the size isn't known.
        let mut told: Option<(Option<u8>, u32)> = None;
        let mut progress = |received: u64, total: Option<u64>| {
            let received_kb = u32::try_from(received / 1024).unwrap_or(u32::MAX);
            let percent = total
                .filter(|total| *total > 0)
                .map(|total| (received.min(total) * 100 / total) as u8);
            let step = (
                percent,
                if percent.is_some() {
                    0
                } else {
                    received_kb / 1024
                },
            );
            if told != Some(step) {
                told = Some(step);
                loading(received_kb, percent);
            }
        };
        if let Err(failure) = self.0.package.load(&version, &mut progress) {
            return self.failed(run, Some(version), failure);
        }
        let mut when = InstallWhen::AfterDictation;
        let mut wish = None;
        let current = self.change(run, |state| {
            state.loaded = Some(version.clone());
            state.failed_before = None;
            when = state.when;
            if when == InstallWhen::AtQuit {
                wish = Self::wish_of(state);
            }
            Some(UpdateLoad::Loaded {
                version: version.clone(),
                when,
                failed_before: None,
            })
        });
        if !current {
            return;
        }
        log::info!("Updates: {version} is loaded and checked; installed {when:?}");
        if when == InstallWhen::AfterDictation {
            self.install_after_dictation(run, version);
        } else {
            self.0.package.remember(wish.as_ref());
        }
    }

    /// Waits until `ready` says yes, as `WaitingForDictation`, as long as
    /// this run still wants to install now and nobody quits; whether it
    /// may go on.
    fn wait_for_dictation(
        &self,
        run: u64,
        version: &str,
        installed: bool,
        ready: impl Fn() -> bool,
    ) -> bool {
        loop {
            {
                let state = self.state();
                if state.run != run
                    || state.quitting
                    || (!installed && state.when != InstallWhen::AfterDictation)
                {
                    return false;
                }
            }
            if ready() {
                return true;
            }
            // The person may have chosen the Quit since `state.when` was
            // looked at: then the version stays told as waiting for it.
            self.change(run, |state| {
                (installed || state.when == InstallWhen::AfterDictation).then(|| {
                    UpdateLoad::WaitingForDictation {
                        version: version.to_string(),
                        installed,
                    }
                })
            });
            let state = self.state();
            if state.run != run || state.quitting {
                return false;
            }
            drop(
                self.0
                    .changed
                    .wait_timeout(state, LOOK_AGAIN)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }

    fn install_after_dictation(&self, run: u64, version: String) {
        let gate = &self.0.gate;
        let ends_process = self.0.package.install_ends_process();
        let ready = || {
            if ends_process {
                gate.hold_if_idle()
            } else {
                gate.idle()
            }
        };
        if !self.wait_for_dictation(run, &version, false, ready) {
            return;
        }
        if self.superseded_on_disk(run, &version) {
            if ends_process && !self.state().quitting {
                gate.release();
            }
            return;
        }
        // Looked at and taken in one step: the run is still the newest,
        // nobody quits, it is still wanted now and the package still here.
        let mut taken = false;
        self.change(run, |state| {
            if state.quitting
                || state.when != InstallWhen::AfterDictation
                || state.loaded.as_deref() != Some(version.as_str())
            {
                return None;
            }
            taken = true;
            state.loaded = None;
            Some(UpdateLoad::Installing {
                version: version.clone(),
                when: InstallWhen::AfterDictation,
            })
        });
        if !taken {
            // A Quit that took the package holds starts itself.
            if ends_process && !self.state().quitting {
                gate.release();
            }
            return;
        }
        if ends_process {
            self.0.package.save_fields();
        }
        log::info!("Updates: installing {version}");
        let installed = self.0.package.install(true);
        // Installed or not, nothing waits for the Quit any more.
        self.0.package.remember(None);
        if let Err(failure) = installed {
            if ends_process {
                gate.release();
            }
            return self.failed(run, Some(version), failure);
        }
        // A Quit that waited for this install ends the app; the next start
        // is the new version.
        if self.state().quitting {
            self.set(
                run,
                UpdateLoad::Restarting {
                    version: version.clone(),
                    when: InstallWhen::AtQuit,
                },
            );
            return;
        }
        if !ends_process && !self.wait_for_dictation(run, &version, true, || gate.hold_if_idle()) {
            return;
        }
        let mut restarts = false;
        self.change(run, |state| {
            restarts = !state.quitting;
            restarts.then(|| UpdateLoad::Restarting {
                version: version.clone(),
                when: InstallWhen::AfterDictation,
            })
        });
        if !restarts {
            return;
        }
        self.0.package.save_fields();
        // A Quit meanwhile ends the app, and nothing starts it again.
        if self.state().quitting {
            return;
        }
        log::info!("Updates: {version} is installed; DanyWhere starts again");
        self.0.package.restart();
    }

    /// Whether the package on disk is `version` or newer already, put
    /// there another way while DanyWhere ran (Homebrew, apt, dnf): then
    /// `version` is never installed over it, and nothing of it waits any
    /// more, neither for the Quit nor for the next start. The restart into
    /// what is on disk is `updates::replaced`'s.
    fn superseded_on_disk(&self, run: u64, version: &str) -> bool {
        let Some(on_disk) = self.0.package.version_on_disk() else {
            return false;
        };
        if super::version::newer(version, &on_disk) {
            return false;
        }
        log::info!(
            "Updates: {on_disk} is on disk already, put there another way; {version} isn't installed over it"
        );
        self.0.package.remember(None);
        self.change(run, |state| {
            if state.loaded.as_deref() == Some(version) {
                state.loaded = None;
            }
            state.failed_before = None;
            Some(UpdateLoad::Idle)
        });
        true
    }

    /// The person quits DanyWhere: new starts are held off, an install
    /// under way is waited for, and a package loaded and not installed yet
    /// is installed now, without starting again; whether one was. It
    /// blocks until installing is over; a second Quit installs nothing.
    pub fn at_quit(&self) -> bool {
        let (run, version) = {
            let mut state = self.state();
            let first = !state.quitting;
            state.quitting = true;
            self.0.changed.notify_all();
            let deadline = Instant::now() + QUIT_WAITS_AT_MOST;
            while matches!(state.load, UpdateLoad::Installing { .. }) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    log::warn!(
                        "Updates: quitting while an update still installs, after {} min",
                        QUIT_WAITS_AT_MOST.as_secs() / 60
                    );
                    return false;
                }
                state = self
                    .0
                    .changed
                    .wait_timeout(state, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            if !first {
                return false;
            }
            let Some(version) = state.loaded.take() else {
                return false;
            };
            // A run still under way (a newer look) ends here.
            state.run += 1;
            (state.run, version)
        };
        if self.superseded_on_disk(run, &version) {
            return false;
        }
        // Nothing may begin while it installs: the process ends after it.
        self.0.gate.hold();
        self.set(
            run,
            UpdateLoad::Installing {
                version: version.clone(),
                when: InstallWhen::AtQuit,
            },
        );
        log::info!("Updates: installing {version} as DanyWhere quits");
        // A panic is a failure as any other: the Quit goes on after it, and
        // macOS's log-out may wait for its end.
        let installed = catch_unwind(AssertUnwindSafe(|| self.0.package.install(false)))
            .unwrap_or_else(|_| Err(Failure::new(InstallFailure::Other, "the installer stopped")));
        match installed {
            Ok(()) => {
                self.0.package.remember(None);
                self.set(
                    run,
                    UpdateLoad::Restarting {
                        version,
                        when: InstallWhen::AtQuit,
                    },
                );
                true
            }
            Err(failure) => {
                let wish = QuitWish {
                    version: version.clone(),
                    failed: Some(failure.reason),
                    tried_at_start: false,
                };
                self.0.package.remember(Some(&wish));
                self.failed(run, Some(version), failure);
                false
            }
        }
    }
}

/// What a run of the installer's thread does.
enum Next {
    /// Look for the newest version, the notes of `shown` read, and load it.
    Look(Option<String>),
    /// Install the package that is here, after the dictation.
    Install(String),
}

#[cfg(test)]
mod tests;

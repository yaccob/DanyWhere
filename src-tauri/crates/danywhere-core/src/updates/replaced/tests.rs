//! The restart into a replaced package against a made-up disk and app,
//! the real coordinator's board and the installer's gate.

use super::*;
use crate::transcription_coordinator::{DictationPhase, FlowStep, PhaseBoard};
use crate::updates::install::{AppWork, DictationGate};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const RUNNING: &str = "0.11.0";
const NEW: &str = "0.12.0";

#[derive(Default)]
struct Seen {
    told: Vec<Option<String>>,
    notes: Vec<Option<RestartNote>>,
    restarts: usize,
    busy_asked: usize,
    /// What the restart asked of the app, in order.
    calls: Vec<&'static str>,
    /// What the app's end came to, where the fake ended it.
    ends: Vec<AppEnd>,
    /// Whether new starts were held while the window was asked.
    held_while_asked: Vec<bool>,
    /// Whether the window came back with the focus, at each time.
    reopened_with_focus: Vec<bool>,
    /// The versions told not to restart by themselves.
    not_restarting: Vec<String>,
}

/// Work done while the window is asked.
type OnShut = Box<dyn FnOnce() + Send>;

/// The app to end, and whether the person ends it.
type QuitWhileStarting = (Arc<Replaced>, bool);

#[derive(Clone)]
struct Host {
    busy: Arc<Mutex<Busy>>,
    /// Busy from the second ask on: something began between the look and
    /// the hold.
    busy_after_first: Arc<Mutex<Option<Busy>>>,
    seen: Arc<Mutex<Seen>>,
    /// What runs from the moment the window was shut on: a key typed in
    /// the last moment.
    on_shut: Arc<Mutex<Option<Busy>>>,
    /// The person quits while the starter starts.
    /// The app ends while the starter starts: by the person's Quit
    /// (`true`) or one the app hears of.
    quit_while_starting: Arc<Mutex<Option<QuitWhileStarting>>>,
    /// The settings window's use, as the app keeps it.
    window: Arc<WindowUse>,
    /// What shutting the window does: it is used meanwhile (`.0`), and
    /// what it answers (`.1`).
    on_shut_window: Arc<Mutex<(bool, WindowShut)>>,
    /// The starter doesn't start.
    starter_fails: Arc<AtomicBool>,
    /// The moment of the look under way, on the looks' clock: a use while
    /// the window is shut is a use at that moment.
    look_at: Arc<Mutex<Option<Instant>>>,
    /// The coordinator's board, to see whether starts are held.
    board: Arc<Mutex<Option<PhaseBoard>>>,
    /// A dictation begins while the window is asked.
    start_on_shut: Arc<AtomicBool>,
    /// The window is used at this moment while it is shut.
    used_on_shut_at: Arc<Mutex<Option<Instant>>>,
    /// Done while the window is asked: work that begins then.
    on_shut_do: Arc<Mutex<Option<OnShut>>>,
    /// The looks' clock where a test runs one ([`run_looks`]): shutting the
    /// window takes `shut_takes` on it, and the starter's start and its
    /// word to stop are noted on it.
    clock: Arc<Mutex<Option<Instant>>>,
    shut_takes: Arc<Mutex<Duration>>,
    starter_started_at: Arc<Mutex<Option<Instant>>>,
    starter_stopped_at: Arc<Mutex<Option<Instant>>>,
}

impl Host {
    fn new() -> Self {
        Self {
            busy: Arc::default(),
            busy_after_first: Arc::default(),
            seen: Arc::default(),
            on_shut: Arc::default(),
            quit_while_starting: Arc::default(),
            window: Arc::default(),
            on_shut_window: Arc::new(Mutex::new((
                false,
                WindowShut {
                    was_shown: true,
                    had_focus: true,
                    unsaved_or_unknown: false,
                },
            ))),
            starter_fails: Arc::default(),
            look_at: Arc::default(),
            board: Arc::default(),
            start_on_shut: Arc::default(),
            used_on_shut_at: Arc::default(),
            on_shut_do: Arc::default(),
            clock: Arc::default(),
            shut_takes: Arc::default(),
            starter_started_at: Arc::default(),
            starter_stopped_at: Arc::default(),
        }
    }
}

impl ReplacedHost for Host {
    fn busy(&self) -> Busy {
        let mut seen = self.seen.lock().unwrap();
        seen.busy_asked += 1;
        if seen.busy_asked > 1 {
            if let Some(later) = *self.busy_after_first.lock().unwrap() {
                return later;
            }
        }
        *self.busy.lock().unwrap()
    }
    fn waiting(&self, version: Option<&str>) {
        self.seen
            .lock()
            .unwrap()
            .told
            .push(version.map(str::to_owned));
    }
    fn not_restarting(&self, version: &str) {
        let mut seen = self.seen.lock().unwrap();
        seen.calls.push("not_restarting");
        seen.not_restarting.push(version.to_owned());
    }
    fn keep_note(&self, note: Option<&RestartNote>) {
        self.seen.lock().unwrap().notes.push(note.cloned());
    }
    fn shut_window(&self) -> WindowShut {
        self.seen.lock().unwrap().calls.push("shut_window");
        if self.start_on_shut.load(Ordering::SeqCst) {
            if let Some(board) = self.board.lock().unwrap().as_ref() {
                board.publish(DictationPhase::Starting);
            }
        }
        if let Some(clock) = self.clock.lock().unwrap().as_mut() {
            *clock += *self.shut_takes.lock().unwrap();
        }
        if let Some(work) = self.on_shut_do.lock().unwrap().take() {
            work();
        }
        if let Some(then) = self.on_shut.lock().unwrap().take() {
            *self.busy.lock().unwrap() = then;
        }
        let held = self
            .board
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|board| board.starts_held());
        self.seen.lock().unwrap().held_while_asked.push(held);
        let (used, shut) = *self.on_shut_window.lock().unwrap();
        if used {
            let at = self.look_at.lock().unwrap().unwrap_or_else(Instant::now);
            self.window.used(at);
        }
        if let Some(at) = *self.used_on_shut_at.lock().unwrap() {
            self.window.used(at);
        }
        shut
    }
    fn window_used_since(&self, since: Instant) -> bool {
        self.window.used_since(since)
    }
    fn reopen_window(&self, focus: bool) {
        let mut seen = self.seen.lock().unwrap();
        seen.calls.push("reopen_window");
        seen.reopened_with_focus.push(focus);
    }
    fn forget_stop(&self) {
        self.seen.lock().unwrap().calls.push("forget_stop");
    }
    fn start_restarter(&self) -> bool {
        self.seen.lock().unwrap().calls.push("start_restarter");
        *self.starter_started_at.lock().unwrap() = *self.clock.lock().unwrap();
        let quit = self.quit_while_starting.lock().unwrap().take();
        if let Some((replaced, by_person)) = quit {
            let end = replaced.app_ends(if by_person {
                Ending::Person
            } else {
                Ending::Other
            });
            self.seen.lock().unwrap().ends.push(end);
        }
        !self.starter_fails.load(Ordering::SeqCst)
    }
    fn stop_starter(&self) {
        self.seen.lock().unwrap().calls.push("stop_starter");
        *self.starter_stopped_at.lock().unwrap() = *self.clock.lock().unwrap();
    }
    fn exit(&self) {
        let mut seen = self.seen.lock().unwrap();
        seen.calls.push("exit");
        seen.restarts += 1;
    }
}

#[derive(Clone)]
struct Disk(Arc<Mutex<OnDisk>>);

impl PackageOnDisk for Disk {
    fn look(&self) -> OnDisk {
        self.0.lock().unwrap().clone()
    }
}

struct World {
    replaced: Replaced,
    board: PhaseBoard,
    work: AppWork,
    jobs: Arc<AtomicBool>,
    disk: Disk,
    host: Host,
    t0: Instant,
}

fn world_with(note: Option<RestartNote>) -> World {
    let board = PhaseBoard::default();
    let work = AppWork::default();
    let jobs = Arc::new(AtomicBool::new(false));
    let jobs_seen = jobs.clone();
    let disk = Disk(Arc::new(Mutex::new(OnDisk::whole(RUNNING))));
    let host = Host::new();
    *host.board.lock().unwrap() = Some(board.clone());
    let replaced = Replaced::new(
        RUNNING,
        note,
        disk.clone(),
        DictationGate::new(board.clone(), work.clone(), move || {
            jobs_seen.load(Ordering::SeqCst)
        }),
        host.clone(),
    );
    World {
        replaced,
        board,
        work,
        jobs,
        disk,
        host,
        t0: Instant::now(),
    }
}

fn world() -> World {
    world_with(None)
}

impl World {
    fn on_disk(&self, on_disk: OnDisk) {
        *self.disk.0.lock().unwrap() = on_disk;
    }
    fn at(&self, seconds: u64) -> Step {
        let at = self.t0 + Duration::from_secs(seconds);
        *self.host.look_at.lock().unwrap() = Some(at);
        self.replaced.look(at)
    }
    fn busy(&self, busy: Busy) {
        self.host.seen.lock().unwrap().busy_asked = 0;
        *self.host.busy.lock().unwrap() = busy;
    }
    fn restarts(&self) -> usize {
        self.host.seen.lock().unwrap().restarts
    }
    fn told(&self) -> Vec<Option<String>> {
        self.host.seen.lock().unwrap().told.clone()
    }
    fn notes(&self) -> Vec<Option<RestartNote>> {
        self.host.seen.lock().unwrap().notes.clone()
    }
    /// The new version lies there from second 0 on and settled by 20.
    fn replaced_and_settled(&self) {
        self.on_disk(OnDisk::whole(NEW));
        assert_eq!(self.at(0), Step::Settling(NEW.into()));
    }
}

fn note(from: &str, to: &str) -> RestartNote {
    RestartNote {
        from: from.into(),
        to: to.into(),
    }
}

#[test]
fn the_running_version_on_disk_restarts_nothing() {
    let world = world();
    for second in [0, 30, 60, 3600] {
        assert_eq!(world.at(second), Step::Nothing);
    }
    // The same version written another way ("v0.11.0", spaces) is the same.
    world.on_disk(OnDisk::whole(" v0.11.0"));
    assert_eq!(world.at(4000), Step::Nothing);
    assert_eq!(world.restarts(), 0);
    assert!(world.told().is_empty());
}

#[test]
fn another_whole_version_restarts_once_it_settled_and_nothing_runs() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(10), Step::Settling(NEW.into()));
    assert_eq!(world.at(19), Step::Settling(NEW.into()));
    assert_eq!(world.restarts(), 0, "not before it settled");
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
    assert_eq!(world.notes(), vec![Some(note(RUNNING, NEW))]);
    assert!(
        world.board.starts_held(),
        "a press from now on is told as an update's restart"
    );
    assert!(world.work.held());
    // Never a second restart from a later look.
    assert_eq!(world.at(60), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
}

#[test]
fn an_older_version_on_disk_is_another_version_too() {
    let world = world();
    world.on_disk(OnDisk::whole("0.10.3"));
    world.at(0);
    assert_eq!(world.at(25), Step::Restarts("0.10.3".into()));
}

#[test]
fn a_package_in_the_middle_of_its_replacement_is_waited_for() {
    let world = world();
    world.replaced_and_settled();
    world.on_disk(OnDisk::NotWhole);
    assert_eq!(world.at(10), Step::Nothing);
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(
        world.at(15),
        Step::Settling(NEW.into()),
        "settling begins anew"
    );
    assert_eq!(world.at(30), Step::Settling(NEW.into()));
    assert_eq!(world.restarts(), 0);
    assert_eq!(world.at(35), Step::Restarts(NEW.into()));
}

#[test]
fn a_package_missing_altogether_never_restarts() {
    let world = world();
    world.on_disk(OnDisk::NotWhole);
    for second in [0, 30, 60, 600] {
        assert_eq!(world.at(second), Step::Nothing);
    }
    assert_eq!(world.restarts(), 0);
}

#[test]
fn a_version_that_changes_while_it_settles_settles_anew() {
    let world = world();
    world.replaced_and_settled();
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.at(15), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(30), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(35), Step::Restarts("0.13.0".into()));
    assert_eq!(world.notes(), vec![Some(note(RUNNING, "0.13.0"))]);
}

/// Each of the phases of a dictation that a restart would cut off: a
/// hold shortcut's press before its hold time (secret), a shown recording,
/// the start, each step of the processing, the insertion.
#[test]
fn a_dictation_from_its_first_press_to_its_last_key_is_waited_for() {
    let phases = [
        DictationPhase::Starting,
        DictationPhase::Recording {
            locked: false,
            shown: false,
        },
        DictationPhase::Recording {
            locked: true,
            shown: true,
        },
        DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: false,
        },
        DictationPhase::Processing {
            step: FlowStep::PostProcessing,
            cancelled: false,
        },
        DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: true,
        },
        DictationPhase::Inserting,
    ];
    for phase in phases {
        let world = world();
        world.replaced_and_settled();
        world.board.publish(phase);
        match world.at(25) {
            Step::Waits { version, busy } => {
                assert_eq!(version, NEW);
                assert!(busy.dictation, "{phase:?}");
            }
            other => panic!("{phase:?}: {other:?}"),
        }
        assert_eq!(world.restarts(), 0, "{phase:?}");
        assert!(
            !world.board.starts_held(),
            "{phase:?}: the dictation goes on"
        );
        world.board.publish(DictationPhase::Idle);
        assert_eq!(world.at(30), Step::Restarts(NEW.into()), "{phase:?}");
    }
}

#[test]
fn history_jobs_and_work_beside_dictations_are_waited_for() {
    let world = world();
    world.replaced_and_settled();
    world.jobs.store(true, Ordering::SeqCst);
    assert!(matches!(world.at(25), Step::Waits { .. }));
    world.jobs.store(false, Ordering::SeqCst);
    let guard = world.work.begin().expect("work begins");
    assert!(matches!(world.at(30), Step::Waits { .. }));
    drop(guard);
    assert_eq!(world.at(35), Step::Restarts(NEW.into()));
}

#[test]
fn whatever_waits_beside_a_dictation_is_waited_for_each_alone() {
    let blockers = [
        Busy {
            context_keys: true,
            ..Busy::default()
        },
        Busy {
            typed_keys: true,
            ..Busy::default()
        },
        Busy {
            clipboard: true,
            ..Busy::default()
        },
        Busy {
            window: true,
            ..Busy::default()
        },
        Busy {
            download: true,
            ..Busy::default()
        },
        Busy {
            copy: true,
            ..Busy::default()
        },
        Busy {
            notice: true,
            ..Busy::default()
        },
        Busy {
            update: true,
            ..Busy::default()
        },
    ];
    for blocker in blockers {
        let world = world();
        world.replaced_and_settled();
        world.busy(blocker);
        for second in [20, 25, 300] {
            assert_eq!(
                world.at(second),
                Step::Waits {
                    version: NEW.into(),
                    busy: blocker
                },
                "{blocker:?}"
            );
        }
        assert_eq!(world.restarts(), 0, "{blocker:?}");
        assert_eq!(
            world.told(),
            vec![Some(NEW.to_string())],
            "{blocker:?}: told once"
        );
        assert!(!world.board.starts_held(), "{blocker:?}");
        assert!(!world.work.held(), "{blocker:?}");
        world.busy(Busy::default());
        assert_eq!(world.at(305), Step::Restarts(NEW.into()), "{blocker:?}");
    }
}

#[test]
fn something_begun_between_the_look_and_the_hold_lets_the_starts_go_again() {
    let world = world();
    world.replaced_and_settled();
    *world.host.busy_after_first.lock().unwrap() = Some(Busy {
        context_keys: true,
        ..Busy::default()
    });
    assert!(matches!(world.at(25), Step::Waits { .. }));
    assert_eq!(world.restarts(), 0);
    assert!(!world.board.starts_held(), "a dictation may start again");
    assert!(!world.work.held());
}

/// A gate whose start came in the very moment of the hold: the dictation
/// wins.
struct StartInTheMoment;

impl StartsGate for StartInTheMoment {
    fn idle(&self) -> bool {
        true
    }
    fn hold_if_idle(&self) -> bool {
        false
    }
    fn hold(&self) {}
    fn release(&self) {}
}

#[test]
fn a_dictation_that_begins_in_the_moment_of_the_restart_wins() {
    let disk = Disk(Arc::new(Mutex::new(OnDisk::whole(NEW))));
    let host = Host::new();
    let replaced = Replaced::new(RUNNING, None, disk, StartInTheMoment, host.clone());
    let t0 = Instant::now();
    replaced.look(t0);
    match replaced.look(t0 + SETTLED_AFTER) {
        Step::Waits { busy, .. } => assert!(busy.dictation),
        other => panic!("{other:?}"),
    }
    assert_eq!(host.seen.lock().unwrap().restarts, 0);
}

#[test]
fn a_package_put_back_to_the_running_version_ends_the_wait() {
    let world = world();
    world.replaced_and_settled();
    world.busy(Busy {
        window: true,
        ..Busy::default()
    });
    assert!(matches!(world.at(25), Step::Waits { .. }));
    world.on_disk(OnDisk::whole(RUNNING));
    assert_eq!(world.at(30), Step::Nothing);
    assert_eq!(world.told(), vec![Some(NEW.to_string()), None]);
    world.busy(Busy::default());
    assert_eq!(world.at(60), Step::Nothing);
    assert_eq!(world.restarts(), 0);
}

#[test]
fn a_restart_that_brought_the_same_version_back_is_never_tried_again_for_it() {
    let world = world_with(Some(note(RUNNING, NEW)));
    world.on_disk(OnDisk::whole(NEW));
    for second in [0, 25, 60, 3600] {
        assert_eq!(world.at(second), Step::Refused(NEW.into()));
    }
    assert_eq!(world.restarts(), 0, "no loop");
    assert!(
        world.notes().is_empty(),
        "the note stays for a start after this one"
    );
    // A still newer version is another matter.
    world.on_disk(OnDisk::whole("0.13.0"));
    world.at(4000);
    assert_eq!(world.at(4020), Step::Restarts("0.13.0".into()));
}

#[test]
fn a_restart_that_brought_the_new_version_lets_its_note_go() {
    let world_after = {
        let board = PhaseBoard::default();
        let host = Host::new();
        let disk = Disk(Arc::new(Mutex::new(OnDisk::whole(NEW))));
        let replaced = Replaced::new(
            NEW,
            Some(note(RUNNING, NEW)),
            disk,
            DictationGate::new(board, AppWork::default(), || false),
            host.clone(),
        );
        (replaced, host)
    };
    let (replaced, host) = world_after;
    assert_eq!(host.seen.lock().unwrap().notes, vec![None]);
    assert_eq!(replaced.look(Instant::now()), Step::Nothing);
}

#[test]
fn the_version_on_disk_is_what_a_whole_package_names() {
    let world = world();
    assert_eq!(world.replaced.version_on_disk(), Some(RUNNING.into()));
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.replaced.version_on_disk(), Some(NEW.into()));
    world.on_disk(OnDisk::NotWhole);
    assert_eq!(world.replaced.version_on_disk(), None);
    // What the last look found, without a look of its own.
    assert_eq!(world.replaced.last_seen_on_disk(), None, "no look yet");
    world.on_disk(OnDisk::whole(NEW));
    world.at(0);
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.replaced.last_seen_on_disk(), Some(NEW.into()));
    world.on_disk(OnDisk::NotWhole);
    world.at(5);
    assert_eq!(world.replaced.last_seen_on_disk(), None);
}

#[test]
fn only_a_macos_bundle_and_a_linux_package_look_and_never_a_development_build() {
    use CopyKind::*;
    for (kind, release, dev, tried) in [
        (MacBundle, true, false, true),
        (LinuxPackage, true, false, true),
        (AppImage, false, false, false),
        (Windows, false, false, false),
        (Other, false, false, false),
    ] {
        assert_eq!(watched(kind, false, false), release, "{kind:?} release");
        assert_eq!(watched(kind, true, false), dev, "{kind:?} development");
        assert_eq!(watched(kind, true, true), tried, "{kind:?} tried out");
    }
}

#[test]
fn the_next_look_comes_sooner_while_something_waits() {
    assert_eq!(Step::Nothing.next_look(), LOOK_EVERY);
    assert_eq!(
        Step::Waits {
            version: NEW.into(),
            busy: Busy::default()
        }
        .next_look(),
        LOOK_WHILE_WAITING
    );
    assert!(Step::Settling(NEW.into()).next_look() <= SETTLED_AFTER);
}

#[test]
fn an_update_already_on_disk_is_offered_no_more() {
    use crate::updates::notice::{offer, Moment, UpdateNotice};
    let moment = Moment {
        phase: DictationPhase::Idle,
        idle_since: None,
        now: 1_797_498_000_000,
    };
    let notice = UpdateNotice::default();
    let installed = installed_now(RUNNING, Some(NEW));
    assert_eq!(installed, NEW);
    assert_eq!(offer(&notice, &installed, NEW, moment), None);
    // A still newer one is offered.
    assert!(offer(&notice, &installed, "0.13.0", moment).is_some());
    // An older or unreadable package on disk changes nothing.
    assert_eq!(installed_now(RUNNING, Some("0.10.0")), RUNNING);
    assert_eq!(installed_now(RUNNING, None), RUNNING);
    assert_eq!(installed_now(RUNNING, Some("not a version")), RUNNING);
    assert!(offer(&notice, &installed_now(RUNNING, None), NEW, moment).is_some());
}

// Round 2.

/// The Finder copies a bundle out of a disk image for longer than
/// `SETTLED_AFTER`: its Info.plist names the new version from the
/// beginning while the program and the helpers still grow. A version that
/// stays the same while its files change hasn't settled.
#[test]
fn a_package_whose_files_still_change_under_the_same_version_settles_anew() {
    let world = world();
    let files = |files| OnDisk::Whole {
        version: NEW.into(),
        files,
    };
    world.on_disk(files(1));
    assert_eq!(world.at(0), Step::Settling(NEW.into()));
    world.on_disk(files(2));
    assert_eq!(world.at(15), Step::Settling(NEW.into()));
    world.on_disk(files(3));
    assert_eq!(
        world.at(30),
        Step::Settling(NEW.into()),
        "its files changed at 15 s and 30 s"
    );
    assert_eq!(world.at(45), Step::Settling(NEW.into()));
    assert_eq!(world.restarts(), 0, "never into a half-copied package");
    assert_eq!(world.at(50), Step::Restarts(NEW.into()), "20 s unchanged");
}

/// A disk that answers only once the test lets it, as `--version` of a
/// new program may take seconds.
#[derive(Clone)]
struct SlowDisk {
    answer: Arc<Mutex<OnDisk>>,
    asked: Arc<std::sync::Barrier>,
    go_on: Arc<std::sync::Barrier>,
}

impl PackageOnDisk for SlowDisk {
    fn look(&self) -> OnDisk {
        self.asked.wait();
        self.go_on.wait();
        self.answer.lock().unwrap().clone()
    }
}

/// What the main thread asks (`get_update_offer` through
/// `last_seen_on_disk`) never waits for a look under way: the look asks
/// the disk, and the app's window on the main thread, without a lock the
/// main thread takes.
#[test]
fn what_the_last_look_found_is_read_while_a_look_waits_for_the_disk() {
    let disk = SlowDisk {
        answer: Arc::new(Mutex::new(OnDisk::whole(NEW))),
        asked: Arc::new(std::sync::Barrier::new(2)),
        go_on: Arc::new(std::sync::Barrier::new(2)),
    };
    let host = Host::new();
    let replaced = Arc::new(Replaced::new(
        RUNNING,
        None,
        disk.clone(),
        DictationGate::new(PhaseBoard::default(), AppWork::default(), || false),
        host,
    ));
    let looking = {
        let replaced = replaced.clone();
        std::thread::spawn(move || replaced.look(Instant::now()))
    };
    disk.asked.wait();
    // The look waits for the disk now.
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = {
        let replaced = replaced.clone();
        std::thread::spawn(move || {
            let _ = sender.send(replaced.last_seen_on_disk());
        })
    };
    let read = receiver.recv_timeout(Duration::from_secs(2));
    disk.go_on.wait();
    looking.join().unwrap();
    reader.join().unwrap();
    assert_eq!(
        read,
        Ok(None),
        "read at once, while the look waited: nothing seen yet"
    );
    assert_eq!(replaced.last_seen_on_disk(), Some(NEW.into()));
}

/// A host whose `busy` reads what the last look found, as the window's
/// command on the main thread does while the look asks the window.
struct ReadsWhileAsked {
    replaced: Arc<std::sync::OnceLock<Arc<Replaced>>>,
    read: Arc<Mutex<Vec<Option<String>>>>,
}

impl ReplacedHost for ReadsWhileAsked {
    fn busy(&self) -> Busy {
        let replaced = self.replaced.get().unwrap().clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(replaced.last_seen_on_disk());
        });
        let read = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("the main thread would wait for ever");
        self.read.lock().unwrap().push(read);
        Busy {
            window: true,
            ..Busy::default()
        }
    }
    fn waiting(&self, _version: Option<&str>) {}
    fn not_restarting(&self, _version: &str) {}
    fn keep_note(&self, _note: Option<&RestartNote>) {}
    fn shut_window(&self) -> WindowShut {
        WindowShut::default()
    }
    fn window_used_since(&self, _since: Instant) -> bool {
        false
    }
    fn reopen_window(&self, _focus: bool) {}
    fn forget_stop(&self) {}
    fn start_restarter(&self) -> bool {
        true
    }
    fn stop_starter(&self) {}
    fn exit(&self) {}
}

#[test]
fn what_the_last_look_found_is_read_while_a_look_asks_the_app() {
    let cell = Arc::new(std::sync::OnceLock::new());
    let read = Arc::new(Mutex::new(Vec::new()));
    let replaced = Arc::new(Replaced::new(
        RUNNING,
        None,
        Disk(Arc::new(Mutex::new(OnDisk::whole(NEW)))),
        DictationGate::new(PhaseBoard::default(), AppWork::default(), || false),
        ReadsWhileAsked {
            replaced: cell.clone(),
            read: read.clone(),
        },
    ));
    cell.set(replaced.clone()).ok().unwrap();
    let t0 = Instant::now();
    replaced.look(t0);
    let looked = {
        let replaced = replaced.clone();
        std::thread::spawn(move || replaced.look(t0 + SETTLED_AFTER))
    };
    let step = looked.join().expect("the look ends");
    assert!(matches!(step, Step::Waits { .. }), "{step:?}");
    assert_eq!(*read.lock().unwrap(), vec![Some(NEW.to_string())]);
}

/// The person quits (`UpdateInstaller::at_quit` holds starts off) in the
/// moment between the restart's hold and its second look at what runs,
/// which sees the update at work and lets go: of its own hold only, so no
/// dictation can begin that the Quit's install would cut off.
#[test]
fn the_restart_letting_go_of_its_hold_keeps_the_quits_hold() {
    let board = PhaseBoard::default();
    let work = AppWork::default();
    let replaced_gate = DictationGate::new(board.clone(), work.clone(), || false)
        .held_as(crate::transcription_coordinator::StartsHolder::Replaced);
    let host = Host::new();
    struct QuitsInBetween {
        host: Host,
        quit: DictationGate<fn() -> bool>,
    }
    impl ReplacedHost for QuitsInBetween {
        fn busy(&self) -> Busy {
            let busy = self.host.busy();
            // The look after the hold, the third.
            if self.host.seen.lock().unwrap().busy_asked == 3 {
                self.quit.hold();
                return Busy {
                    update: true,
                    ..busy
                };
            }
            busy
        }
        fn waiting(&self, version: Option<&str>) {
            self.host.waiting(version)
        }
        fn not_restarting(&self, version: &str) {
            self.host.not_restarting(version)
        }
        fn keep_note(&self, note: Option<&RestartNote>) {
            self.host.keep_note(note)
        }
        fn shut_window(&self) -> WindowShut {
            self.host.shut_window()
        }
        fn window_used_since(&self, since: Instant) -> bool {
            self.host.window_used_since(since)
        }
        fn reopen_window(&self, focus: bool) {
            self.host.reopen_window(focus)
        }
        fn forget_stop(&self) {
            self.host.forget_stop()
        }
        fn start_restarter(&self) -> bool {
            self.host.start_restarter()
        }
        fn stop_starter(&self) {
            self.host.stop_starter()
        }
        fn exit(&self) {
            self.host.exit()
        }
    }
    let replaced = Replaced::new(
        RUNNING,
        None,
        Disk(Arc::new(Mutex::new(OnDisk::whole(NEW)))),
        replaced_gate,
        QuitsInBetween {
            host: host.clone(),
            quit: DictationGate::new(board.clone(), work.clone(), (|| false) as fn() -> bool),
        },
    );
    let t0 = Instant::now();
    replaced.look(t0);
    assert!(matches!(
        replaced.look(t0 + SETTLED_AFTER),
        Step::Waits {
            busy: Busy { update: true, .. },
            ..
        }
    ));
    assert_eq!(host.seen.lock().unwrap().restarts, 0);
    assert!(board.starts_held(), "the Quit's hold stays");
    assert!(work.held(), "the Quit's hold of new work stays");
    assert!(work.begin().is_none());
}

/// The real race against the coordinator's board: a start published
/// between the look at what runs and the hold wins; the restart waits for
/// it and holds nothing.
#[test]
fn a_start_between_the_look_and_the_hold_wins_against_the_real_board() {
    let board = PhaseBoard::default();
    let work = AppWork::default();
    struct StartsInBetween {
        host: Host,
        board: PhaseBoard,
    }
    impl ReplacedHost for StartsInBetween {
        fn busy(&self) -> Busy {
            let busy = self.host.busy();
            // After the first look at what runs, before the hold.
            if self.host.seen.lock().unwrap().busy_asked == 1 {
                self.board.publish(DictationPhase::Starting);
            }
            busy
        }
        fn waiting(&self, version: Option<&str>) {
            self.host.waiting(version)
        }
        fn not_restarting(&self, version: &str) {
            self.host.not_restarting(version)
        }
        fn keep_note(&self, note: Option<&RestartNote>) {
            self.host.keep_note(note)
        }
        fn shut_window(&self) -> WindowShut {
            self.host.shut_window()
        }
        fn window_used_since(&self, since: Instant) -> bool {
            self.host.window_used_since(since)
        }
        fn reopen_window(&self, focus: bool) {
            self.host.reopen_window(focus)
        }
        fn forget_stop(&self) {
            self.host.forget_stop()
        }
        fn start_restarter(&self) -> bool {
            self.host.start_restarter()
        }
        fn stop_starter(&self) {
            self.host.stop_starter()
        }
        fn exit(&self) {
            self.host.exit()
        }
    }
    let host = Host::new();
    let replaced = Replaced::new(
        RUNNING,
        None,
        Disk(Arc::new(Mutex::new(OnDisk::whole(NEW)))),
        DictationGate::new(board.clone(), work.clone(), || false)
            .held_as(crate::transcription_coordinator::StartsHolder::Replaced),
        StartsInBetween {
            host: host.clone(),
            board: board.clone(),
        },
    );
    let t0 = Instant::now();
    replaced.look(t0);
    match replaced.look(t0 + SETTLED_AFTER) {
        Step::Waits { busy, .. } => assert!(busy.dictation),
        other => panic!("{other:?}"),
    }
    assert_eq!(host.seen.lock().unwrap().restarts, 0, "the dictation wins");
    assert!(!board.starts_held(), "its start went through");
    assert!(!work.held());
    // Once it is over, the restart comes and holds every start after it.
    board.publish(DictationPhase::Idle);
    host.seen.lock().unwrap().busy_asked = 5;
    assert_eq!(
        replaced.look(t0 + SETTLED_AFTER + LOOK_WHILE_WAITING),
        Step::Restarts(NEW.into())
    );
    assert!(board.starts_held());
}

fn shown() -> WindowLook {
    WindowLook {
        shown: true,
        minimized: false,
    }
}

#[test]
fn a_window_counts_as_in_use_only_while_somebody_works_in_it() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    assert!(
        !window.in_use(shown(), t0),
        "shown and never used: DanyWhere opened it, nobody worked in it"
    );
    window.used(t0);
    assert!(window.in_use(shown(), t0), "a key or a click in it");
    assert!(
        !window.in_use(WindowLook::default(), t0),
        "closed to the tray"
    );
    assert!(
        !window.in_use(
            WindowLook {
                shown: true,
                minimized: true
            },
            t0
        ),
        "minimized, where the system says so (not Linux on Wayland)"
    );
    let minute = Duration::from_secs(60);
    assert!(
        window.in_use(shown(), t0 + WINDOW_LEFT_AFTER - minute),
        "left for a while: somebody may come back to what they typed"
    );
    assert!(
        !window.in_use(shown(), t0 + WINDOW_LEFT_AFTER),
        "left alone for ten minutes, focused or not"
    );
    window.used(t0 + WINDOW_LEFT_AFTER + minute);
    assert!(window.in_use(shown(), t0 + 2 * WINDOW_LEFT_AFTER));
    // A use told late, for an earlier moment, doesn't take a later back.
    window.used(t0);
    assert!(window.in_use(shown(), t0 + 2 * WINDOW_LEFT_AFTER));
    assert!(WINDOW_USE_TOLD_EVERY < WINDOW_LEFT_AFTER);
}

/// The notice that a new version waits and the one of a package for
/// another processor (`package_fit`) each keep their place.
#[test]
fn the_waiting_notice_leaves_the_wrong_package_notice_alone() {
    use crate::notices::{self, Notice, NoticeCode, NoticeSource};
    let app = crate::fake_app::FakeApp::default();
    let codes = |app: &crate::fake_app::FakeApp| {
        let mut codes: Vec<NoticeCode> = notices::active(&app.notices)
            .into_iter()
            .map(|notice| notice.code)
            .collect();
        codes.sort_by_key(|code| format!("{code:?}"));
        codes
    };
    notices::raise(
        &app,
        Notice::new(NoticeCode::WrongPackage, NoticeSource::Package),
    );
    tell_waiting(&app, Some(NEW));
    assert_eq!(
        codes(&app),
        vec![NoticeCode::PackageReplaced, NoticeCode::WrongPackage]
    );
    tell_waiting(&app, None);
    assert_eq!(codes(&app), vec![NoticeCode::WrongPackage]);
}

/// Text typed in the settings window and not saved lives only in the
/// window: a restart would take it. It holds the restart up however the
/// window shows, closed to the tray, minimized or left for hours, until it
/// is saved, cancelled or typed back.
#[test]
fn unsaved_input_holds_the_restart_however_the_window_shows() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    window.unsaved(true);
    let looks = [
        shown(),
        WindowLook::default(),
        WindowLook {
            shown: true,
            minimized: true,
        },
    ];
    for look in looks {
        for later in [Duration::ZERO, WINDOW_LEFT_AFTER, 10 * WINDOW_LEFT_AFTER] {
            assert!(window.in_use(look, t0 + later), "{look:?} after {later:?}");
        }
    }
    window.unsaved(false);
    for look in looks {
        assert!(!window.in_use(look, t0), "{look:?}: saved");
    }
}

/// The person quits (the tray's Quit, ⌘Q, a signal): from then on no look
/// restarts, so DanyWhere doesn't come back hidden after a Quit, also
/// where a Quit installs nothing and the update installer is idle.
#[test]
fn the_apps_end_is_never_a_restart() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(
        world.replaced.app_ends(Ending::Other),
        AppEnd::NoRestart,
        "no restart had begun"
    );
    for second in [20, 25, 300] {
        assert_eq!(world.at(second), Step::Nothing);
    }
    assert_eq!(world.restarts(), 0);
    assert!(world.notes().is_empty(), "no note against a second restart");
}

/// Once the restart ends the app itself, the end the app hears is its
/// own; the person's Quit after the restart began (the tray's, while the
/// app's end still runs) tells its starter to start nothing.
#[test]
fn a_quit_after_the_restart_began_stops_its_starter() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
    assert_eq!(
        world.replaced.app_ends(Ending::OwnRestart),
        AppEnd::Restarts,
        "its own end"
    );
    assert_eq!(
        world.replaced.app_ends(Ending::Other),
        AppEnd::Restarts,
        "`RunEvent::Exit` after its own end"
    );
    assert_eq!(
        world.replaced.app_ends(Ending::Person),
        AppEnd::StopStarter,
        "the person's Quit"
    );
}

/// A Quit (⌘Q, a signal, the tray's) in the moment the starter starts,
/// before the restart ends the app: the starter is told to start nothing,
/// and the restart doesn't end the app itself; the Quit does.
#[test]
fn a_quit_while_the_starter_starts_stops_it() {
    for by_person in [false, true] {
        let world = world();
        let host = world.host.clone();
        let replaced = Arc::new(world.replaced);
        *host.quit_while_starting.lock().unwrap() = Some((replaced.clone(), by_person));
        *world.disk.0.lock().unwrap() = OnDisk::whole(NEW);
        replaced.look(world.t0);
        assert_eq!(
            replaced.look(world.t0 + SETTLED_AFTER),
            Step::Restarts(NEW.into())
        );
        let seen = host.seen.lock().unwrap();
        assert_eq!(seen.ends, vec![AppEnd::StopStarter]);
        assert_eq!(seen.restarts, 0, "the restart doesn't end the app itself");
        assert!(!seen.calls.contains(&"exit"), "{:?}", seen.calls);
    }
}

/// From the moment the restart is decided the settings window takes no
/// more input: it is taken off the screen first, and what runs is looked
/// at once more after, before the starter starts.
#[test]
fn the_window_is_shut_before_the_restart_and_looked_at_once_more() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    let seen = world.host.seen.lock().unwrap();
    assert_eq!(
        seen.calls,
        vec!["shut_window", "forget_stop", "start_restarter", "exit"]
    );
    assert_eq!(seen.busy_asked, 3, "once more after the window was shut");
}

/// A key typed into the window in the last moment, told while the window
/// is being shut: the restart doesn't come, the window comes back and
/// dictations may start again.
#[test]
fn text_typed_in_the_last_moment_keeps_the_restart_off_and_the_window_back() {
    let world = world();
    world.replaced_and_settled();
    let typed = Busy {
        window: true,
        ..Busy::default()
    };
    *world.host.on_shut.lock().unwrap() = Some(typed);
    assert_eq!(
        world.at(20),
        Step::Waits {
            version: NEW.into(),
            busy: typed
        }
    );
    assert_eq!(world.restarts(), 0);
    assert_eq!(
        world.host.seen.lock().unwrap().calls,
        vec!["shut_window", "reopen_window"]
    );
    assert!(!world.board.starts_held());
    assert!(!world.work.held());
    assert!(world.notes().is_empty());
}

/// A restart that doesn't end the app (its end hung, the starter never
/// came) is given up after `RESTART_GIVEN_UP_AFTER`: dictations start
/// again, its starter is told to start nothing, its note goes, and the
/// restart is tried again once the package settled anew.
#[test]
fn a_restart_that_never_ends_the_app_is_given_up_and_tried_again() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    let given_up = 20 + RESTART_GIVEN_UP_AFTER.as_secs();
    assert_eq!(world.at(given_up - 1), Step::Restarts(NEW.into()));
    assert!(world.board.starts_held(), "held while it may still come");
    assert_eq!(world.at(given_up), Step::Settling(NEW.into()));
    assert!(!world.board.starts_held(), "dictations start again");
    assert!(!world.work.held());
    assert_eq!(
        world.notes(),
        vec![Some(note(RUNNING, NEW)), None],
        "no note that would refuse this version after a start by hand"
    );
    assert!(world
        .host
        .seen
        .lock()
        .unwrap()
        .calls
        .contains(&"stop_starter"));
    assert_eq!(world.restarts(), 1);
    assert_eq!(
        world.at(given_up + SETTLED_AFTER.as_secs()),
        Step::Restarts(NEW.into())
    );
    assert_eq!(world.restarts(), 2, "tried again");
}

/// A restart under way while the app ends isn't given up: the end comes.
#[test]
fn a_restart_while_the_app_ends_is_not_given_up() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    world.replaced.app_ends(Ending::Other);
    assert_eq!(world.at(1000), Step::Restarts(NEW.into()));
    assert!(world.board.starts_held());
}

/// The package taken away while its version waited: the waiting notice
/// goes, and comes again once a package is back and waits.
#[test]
fn a_package_gone_from_disk_ends_the_waiting_notice() {
    let world = world();
    world.replaced_and_settled();
    world.busy(Busy {
        download: true,
        ..Busy::default()
    });
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert_eq!(world.told(), vec![Some(NEW.to_string())]);
    world.on_disk(OnDisk::NotWhole);
    assert_eq!(world.at(25), Step::Nothing);
    assert_eq!(world.told(), vec![Some(NEW.to_string()), None]);
    world.on_disk(OnDisk::NotWhole);
    world.at(30);
    assert_eq!(world.told().len(), 2, "told once");
    world.on_disk(OnDisk::whole(NEW));
    world.at(35);
    assert!(matches!(world.at(55), Step::Waits { .. }));
    assert_eq!(
        world.told(),
        vec![Some(NEW.to_string()), None, Some(NEW.to_string())]
    );
}

/// The window's page loaded anew or the window gone: what was typed there
/// went with it, and the restart isn't held up by it for ever.
#[test]
fn a_page_loaded_anew_or_a_window_gone_holds_nothing_typed() {
    let window = WindowUse::default();
    let t0 = Instant::now();
    let hidden = WindowLook::default();
    window.unsaved(true);
    assert!(window.in_use(hidden, t0));
    window.page_gone();
    assert!(!window.in_use(hidden, t0));
}

/// A start hidden, as on the Mac with Homebrew (`--start-hidden`, launched
/// as Accessory) where the page, finding Accessibility not granted, shows
/// and focuses the window itself (`show_main_window_command`), and nobody
/// touches it: the restart comes once the package settled, not ten minutes
/// after the start.
#[test]
fn a_window_the_app_showed_itself_at_a_hidden_start_holds_nothing_up() {
    let t0 = Instant::now();
    let window = WindowUse::default();
    // The page shows the window: tao tells its focus gained, and lost
    // again where another application takes the front.
    window.heard(WindowSignal::Focused, t0);
    window.heard(WindowSignal::Focused, t0 + Duration::from_secs(1));
    // The package is replaced 40 s later and settles 20 s after that.
    assert!(
        !window.in_use(shown(), t0 + Duration::from_secs(60)),
        "shown and focused by DanyWhere, never used"
    );
    // The person's own opening, or a key in it, is a use.
    window.heard(WindowSignal::OpenedByPerson, t0 + Duration::from_secs(61));
    assert!(window.in_use(shown(), t0 + Duration::from_secs(62)));
    let other = WindowUse::default();
    other.heard(WindowSignal::Input, t0);
    assert!(other.in_use(shown(), t0 + Duration::from_secs(1)));
}

/// ⌘Q, the Dock's Quit, a log-out or a signal after the restart asked for
/// its end and before the app heard it: not the restart's own end (that
/// one comes with its own exit code), so its starter is told to start
/// nothing; the own end heard after it changes nothing.
#[test]
fn a_quit_of_the_systems_in_the_moment_of_the_restart_stops_its_starter() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.replaced.app_ends(Ending::Other), AppEnd::StopStarter);
    assert_eq!(
        world.replaced.app_ends(Ending::OwnRestart),
        AppEnd::NoRestart,
        "the starter stays told"
    );
    assert_eq!(world.replaced.app_ends(Ending::Other), AppEnd::NoRestart);
}

/// The restart asked for the app's end and the app didn't hear of it
/// within `RESTART_GIVEN_UP_AFTER` (its event loop hung): given up, the
/// window it took off the screen comes back, and the end it asked for,
/// heard once the event loop runs again, doesn't happen: the app runs on,
/// and a dictation begun since isn't cut off.
#[test]
fn an_end_the_given_up_restart_asked_for_keeps_the_app_running() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    let given_up = 20 + RESTART_GIVEN_UP_AFTER.as_secs();
    assert_eq!(world.at(given_up), Step::Settling(NEW.into()));
    assert_eq!(
        world.host.seen.lock().unwrap().calls,
        vec![
            "shut_window",
            "forget_stop",
            "start_restarter",
            "exit",
            "stop_starter",
            "reopen_window"
        ],
        "the window comes back"
    );
    world.board.publish(DictationPhase::Starting);
    assert_eq!(
        world.replaced.app_ends(Ending::OwnRestart),
        AppEnd::KeepRunning
    );
    // A Quit after it ends the app as any Quit does.
    assert_eq!(world.replaced.app_ends(Ending::Person), AppEnd::NoRestart);
}

/// A starter that doesn't start: the app isn't ended (Tauri's own restart
/// would know nothing of a Quit's word to stop), the restart is given up at
/// once, the window comes back, dictations start again, and it is tried
/// again after `RESTART_GIVEN_UP_AFTER`, not at every look.
#[test]
fn a_starter_that_doesnt_start_ends_nothing_and_is_tried_again() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Nothing);
    {
        let seen = world.host.seen.lock().unwrap();
        assert!(!seen.calls.contains(&"exit"), "{:?}", seen.calls);
        assert!(seen.calls.contains(&"reopen_window"), "{:?}", seen.calls);
    }
    assert!(!world.board.starts_held());
    assert!(!world.work.held());
    assert_eq!(world.notes(), vec![Some(note(RUNNING, NEW)), None]);
    world.host.starter_fails.store(false, Ordering::SeqCst);
    assert_eq!(world.at(25), Step::Settling(NEW.into()));
    let again = 20 + RESTART_GIVEN_UP_AFTER.as_secs();
    assert_eq!(
        world.at(again - 1),
        Step::Settling(NEW.into()),
        "not at every look"
    );
    assert_eq!(world.at(again), Step::Restarts(NEW.into()));
    assert_eq!(world.restarts(), 1);
}

/// The person opens the window from the tray, or clicks in it, between the
/// second look and the moment it is taken off the screen: the third look
/// sees the use although the window is hidden by then, so the restart
/// doesn't come and the window comes back.
#[test]
fn a_use_of_the_window_while_it_is_shut_keeps_the_restart_off() {
    let world = world();
    world.replaced_and_settled();
    world.host.on_shut_window.lock().unwrap().0 = true;
    assert!(matches!(
        world.at(20),
        Step::Waits {
            busy: Busy { window: true, .. },
            ..
        }
    ));
    assert_eq!(world.restarts(), 0);
    assert_eq!(
        world.host.seen.lock().unwrap().calls,
        vec!["shut_window", "reopen_window"]
    );
    assert!(!world.board.starts_held());
}

/// The window, asked once it is off the screen, says it holds text typed
/// and not saved, or doesn't answer at all: the restart doesn't come.
#[test]
fn a_window_that_answers_unsaved_or_not_at_all_keeps_the_restart_off() {
    let world = world();
    world.replaced_and_settled();
    world.host.on_shut_window.lock().unwrap().1 = WindowShut {
        was_shown: false,
        had_focus: false,
        unsaved_or_unknown: true,
    };
    assert!(matches!(
        world.at(20),
        Step::Waits {
            busy: Busy { window: true, .. },
            ..
        }
    ));
    assert_eq!(world.restarts(), 0);
    assert!(!world.board.starts_held());
}

/// The window's answer to the question asked once it is off the screen:
/// one that comes later than any fixed wait counts, an answer to an older
/// question is no answer, and none within the limit is `None`.
#[test]
fn the_windows_answer_is_waited_for() {
    let window = Arc::new(WindowUse::default());
    let asked = window.ask();
    let answering = window.clone();
    let late = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        answering.answered(asked, true);
    });
    assert_eq!(
        window.answer_within(asked, Duration::from_secs(5)),
        Some(true)
    );
    late.join().unwrap();
    assert!(window.in_use(WindowLook::default(), Instant::now()));
    let again = window.ask();
    window.answered(asked, false);
    assert_eq!(
        window.answer_within(again, Duration::from_millis(50)),
        None,
        "an old question's answer"
    );
    assert!(!window.in_use(WindowLook::default(), Instant::now()));
}

/// A use of the window counts from its moment on, whatever shows now.
#[test]
fn a_use_counts_since_its_moment() {
    let window = WindowUse::default();
    let t0 = Instant::now();
    assert!(!window.used_since(t0));
    window.heard(WindowSignal::OpenedByPerson, t0 + Duration::from_secs(1));
    assert!(window.used_since(t0));
    assert!(!window.used_since(t0 + Duration::from_secs(2)));
}

/// A window that doesn't answer keeps the restart off, as one with text
/// typed and not saved does, but not for ever: after `UNANSWERED_AT_MOST`
/// questions in a row its last word counts; an answer starts the count
/// anew.
#[test]
fn a_window_that_never_answers_holds_the_restart_off_a_few_times_only() {
    let window = WindowUse::default();
    assert!(window.unsaved_by_answer(Some(true)));
    assert!(!window.unsaved_by_answer(Some(false)));
    for _ in 1..UNANSWERED_AT_MOST {
        assert!(window.unsaved_by_answer(None), "not known");
    }
    assert!(
        !window.unsaved_by_answer(None),
        "its last word: nothing typed"
    );
    assert!(!window.unsaved_by_answer(Some(false)));
    assert!(window.unsaved_by_answer(None), "counted anew");
    window.unsaved(true);
    for _ in 0..UNANSWERED_AT_MOST + 2 {
        assert!(window.unsaved_by_answer(None), "its last word: typed");
    }
}

/// A use of the window counts for the restart's last look only from the
/// moment that look began: one before it (seen by the looks before as a
/// window left alone, or a window hidden since) doesn't keep the restart
/// off; one while the window is being shut does.
#[test]
fn a_use_counts_for_the_last_look_only_from_the_moment_it_began() {
    let world = world();
    world.replaced_and_settled();
    // Used and then hidden by the person, half a minute before the look.
    world.window_used_at(Duration::from_secs(0));
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    let world = world_with(None);
    world.replaced_and_settled();
    world.host.on_shut_window.lock().unwrap().0 = true;
    assert!(matches!(world.at(20), Step::Waits { .. }), "used meanwhile");
}

impl World {
    /// The window was used `after` the world began.
    fn window_used_at(&self, after: Duration) {
        self.host.window.used(self.t0 + after);
    }
    fn calls(&self) -> Vec<&'static str> {
        self.host.seen.lock().unwrap().calls.clone()
    }
}

/// A window that wasn't on the screen (closed to the tray, minimized) is
/// never brought back by a restart that doesn't come: only one the restart
/// took off the screen.
#[test]
fn a_window_that_didnt_show_isnt_opened_by_a_restart_that_doesnt_come() {
    let world = world();
    world.replaced_and_settled();
    world.host.on_shut_window.lock().unwrap().1 = WindowShut {
        unsaved_or_unknown: true,
        ..WindowShut::default()
    };
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert!(
        !world.calls().contains(&"reopen_window"),
        "{:?}",
        world.calls()
    );
    // The same with a use while it is asked.
    let world = world_with(None);
    world.replaced_and_settled();
    *world.host.on_shut_window.lock().unwrap() = (true, WindowShut::default());
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert!(
        !world.calls().contains(&"reopen_window"),
        "{:?}",
        world.calls()
    );
}

/// While the window is asked whether it holds text typed (up to three
/// seconds), new starts aren't held: a press then starts its dictation,
/// and the restart waits for it. They are held only once nothing else
/// keeps the restart off.
#[test]
fn starts_go_while_the_window_is_asked() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(
        world.host.seen.lock().unwrap().held_while_asked,
        vec![false],
        "not held while asked"
    );
    assert!(world.board.starts_held(), "held once decided");
}

/// A starter that didn't start leaves no word to stop behind: there is no
/// starter to read it.
#[test]
fn a_starter_that_didnt_start_is_told_nothing() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Nothing);
    assert!(
        !world.calls().contains(&"stop_starter"),
        "{:?}",
        world.calls()
    );
}

/// The person quits after a restart was given up and before the end that
/// restart asked for is heard: the Quit came first, and that end ends the
/// app with it rather than being kept from happening.
#[test]
fn the_end_a_given_up_restart_asked_for_after_a_quit_ends_the_app() {
    let world = world();
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    let given_up = 20 + RESTART_GIVEN_UP_AFTER.as_secs();
    assert_eq!(world.at(given_up), Step::Settling(NEW.into()));
    assert_eq!(world.replaced.app_ends(Ending::Person), AppEnd::NoRestart);
    assert_eq!(
        world.replaced.app_ends(Ending::OwnRestart),
        AppEnd::NoRestart,
        "the app ends"
    );
}

/// The window the restart took off the screen comes back with the focus
/// only where it had it: one shown behind another application stays
/// behind it, and keys typed meanwhile go where they went.
#[test]
fn the_window_comes_back_with_the_focus_only_where_it_had_it() {
    for had_focus in [false, true] {
        let world = world();
        world.replaced_and_settled();
        *world.host.on_shut_window.lock().unwrap() = (
            true,
            WindowShut {
                was_shown: true,
                had_focus,
                unsaved_or_unknown: false,
            },
        );
        assert!(matches!(world.at(20), Step::Waits { .. }));
        assert_eq!(
            world.host.seen.lock().unwrap().reopened_with_focus,
            vec![had_focus]
        );
    }
    // Given up after its time: the same.
    let world = world();
    world.replaced_and_settled();
    world.host.on_shut_window.lock().unwrap().1.had_focus = false;
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    world.at(20 + RESTART_GIVEN_UP_AFTER.as_secs());
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![false]
    );
}

/// At the looks' own rhythm a restart is given up at
/// `RESTART_GIVEN_UP_AFTER` to the second, not at the next look after it.
#[test]
fn at_the_looks_own_rhythm_a_restart_is_given_up_at_its_time() {
    let world = world();
    world.replaced_and_settled();
    let began = 20;
    let mut at = began;
    let mut step = world.at(at);
    assert_eq!(step, Step::Restarts(NEW.into()));
    while !world.calls().contains(&"stop_starter") {
        at += step.next_look().as_secs();
        step = world.at(at);
    }
    assert_eq!(at - began, RESTART_GIVEN_UP_AFTER.as_secs());
}

/// A use of the window counts for the last look from the moment that look
/// began exactly: one a moment before it doesn't, one at it or a moment
/// after it does.
#[test]
fn a_use_counts_for_the_last_look_from_its_moment_exactly() {
    let moment = Duration::from_millis(1);
    let look = Duration::from_secs(20);
    for (used, restarts) in [(look - moment, true), (look, false), (look + moment, false)] {
        let world = world();
        world.replaced_and_settled();
        *world.host.used_on_shut_at.lock().unwrap() = Some(world.t0 + used);
        let step = world.at(20);
        assert_eq!(
            step == Step::Restarts(NEW.into()),
            restarts,
            "used at {used:?}: {step:?}"
        );
    }
}

/// A dictation that began while the window was asked has its application
/// in front: the window comes back without taking the focus, also where
/// it had it.
#[test]
fn a_window_given_back_for_a_dictation_takes_no_focus() {
    let world = world();
    world.replaced_and_settled();
    world.host.start_on_shut.store(true, Ordering::SeqCst);
    assert!(matches!(
        world.at(20),
        Step::Waits {
            busy: Busy {
                dictation: true,
                ..
            },
            ..
        }
    ));
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![false]
    );
}

/// A restart given up `RESTART_TRIES_AT_MOST` times in a row (here a
/// starter that never starts) isn't tried again for that version: the
/// window isn't taken off the screen any more, and the person is told to
/// quit and open DanyWhere. A newer version is tried anew.
#[test]
fn a_restart_given_up_too_often_is_not_tried_again() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    let shut = |world: &World| {
        world
            .calls()
            .iter()
            .filter(|call| **call == "shut_window")
            .count()
    };
    assert_eq!(shut(&world), RESTART_TRIES_AT_MOST as usize);
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    for later in [at, at + 600, at + 3600] {
        assert_eq!(world.at(later), Step::Refused(NEW.into()));
    }
    assert_eq!(shut(&world), RESTART_TRIES_AT_MOST as usize);
    world.host.starter_fails.store(false, Ordering::SeqCst);
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.at(at + 4000), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(at + 4020), Step::Restarts("0.13.0".into()));
}

/// Restarts whose app didn't end count alike, and an end of the app by a
/// signal while one is under way tells its starter, as any end does.
#[test]
fn restarts_whose_app_didnt_end_count_too_and_a_signal_stops_the_starter() {
    let world = world();
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        assert_eq!(world.at(at), Step::Restarts(NEW.into()));
        at += RESTART_GIVEN_UP_AFTER.as_secs();
        world.at(at);
        at += SETTLED_AFTER.as_secs();
        world.at(at);
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    let world = world_with(None);
    world.replaced_and_settled();
    assert_eq!(world.at(20), Step::Restarts(NEW.into()));
    assert_eq!(world.replaced.app_ends(Ending::Signal), AppEnd::StopStarter);
    assert_eq!(world.replaced.app_ends(Ending::Other), AppEnd::NoRestart);
    assert_eq!(world.replaced.app_ends(Ending::Person), AppEnd::StopStarter);
}

// ---- round 8: the notice of a version refused, and the count in a row ----

/// Gives the restart as `NEW` up `RESTART_TRIES_AT_MOST` times (a starter
/// that never starts); the second of the last look.
fn given_up_for_good(world: &World) -> u64 {
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        vec![NEW.to_string()]
    );
    at
}

/// The person was told to quit and open DanyWhere for `NEW`. The package
/// is written once more (the same version installed again: a look finds it
/// in the middle) and lies there whole again: nothing restarts by itself,
/// so the person still has to be told.
#[test]
fn the_word_to_reopen_outlives_a_look_in_the_middle_of_a_reinstall() {
    let world = world();
    let at = given_up_for_good(&world);
    world.on_disk(OnDisk::NotWhole);
    world.at(at + 30);
    world.on_disk(OnDisk::whole(NEW));
    for later in [at + 60, at + 90, at + 600] {
        assert_eq!(world.at(later), Step::Refused(NEW.into()));
    }
    let seen = world.host.seen.lock().unwrap();
    let cleared_last = seen.told.last() == Some(&None);
    assert!(
        !cleared_last || seen.not_restarting.len() > 1,
        "the notice was taken away ({:?}) and never said again ({:?}), while nothing restarts",
        seen.told,
        seen.not_restarting
    );
}

/// "In a row": two restarts given up, then the package is back at the
/// running version for a while (nothing to restart for), then `NEW` lies
/// there anew. Its first restart given up is one, not the third.
#[test]
fn give_ups_before_the_package_went_back_dont_count_in_a_row() {
    let world = world();
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.replaced_and_settled();
    let mut at = 20;
    for _ in 0..RESTART_TRIES_AT_MOST - 1 {
        while !matches!(world.at(at), Step::Nothing) {
            at += 5;
        }
        at += 5;
    }
    world.on_disk(OnDisk::whole(RUNNING));
    assert_eq!(world.at(at + 3600), Step::Nothing);
    world.on_disk(OnDisk::whole(NEW));
    at += 7200;
    while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
        at += 5;
    }
    assert_eq!(
        world.host.seen.lock().unwrap().not_restarting,
        Vec::<String>::new(),
        "one restart given up since the package came anew"
    );
}

/// A version whose restart brought the running one back (the note) is
/// never tried again; that holds after another version was given up too.
#[test]
fn a_version_refused_by_its_note_stays_refused_after_another_was_given_up() {
    let world = world_with(Some(note(RUNNING, NEW)));
    world.host.starter_fails.store(true, Ordering::SeqCst);
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.at(0), Step::Refused(NEW.into()));
    world.on_disk(OnDisk::whole("0.13.0"));
    let mut at = 0;
    for _ in 0..RESTART_TRIES_AT_MOST {
        while !matches!(world.at(at), Step::Nothing | Step::Refused(_)) {
            at += 5;
        }
        at += 5;
    }
    assert_eq!(world.at(at), Step::Refused("0.13.0".into()));
    world.on_disk(OnDisk::whole(NEW));
    assert_eq!(world.at(at + 30), Step::Refused(NEW.into()));
}

/// The person is told for `NEW`; a newer version lies there and its
/// restart is under way: the word that `NEW` doesn't restart is over.
#[test]
fn the_word_to_reopen_goes_once_a_newer_version_restarts() {
    let world = world();
    let at = given_up_for_good(&world);
    world.host.starter_fails.store(false, Ordering::SeqCst);
    world.on_disk(OnDisk::whole("0.13.0"));
    assert_eq!(world.at(at + 30), Step::Settling("0.13.0".into()));
    assert_eq!(world.at(at + 50), Step::Restarts("0.13.0".into()));
    // Given up once: tried again later, and nothing says of 0.12.0 any more.
    world.at(at + 50 + RESTART_GIVEN_UP_AFTER.as_secs());
    let seen = world.host.seen.lock().unwrap();
    assert!(
        seen.told.iter().skip_while(|told| told.is_some()).count() > 0
            || seen
                .told
                .last()
                .is_some_and(|told| told.as_deref() == Some("0.13.0")),
        "the notice still names {NEW}: told {:?}",
        seen.told
    );
}

/// Work beside a dictation that began while the window was asked (a
/// History job, "Paste Last") keeps the restart off, as a dictation does,
/// but takes no application's place in front: a window that had the focus
/// comes back with it.
#[test]
fn a_window_given_back_for_work_beside_a_dictation_keeps_its_focus() {
    let world = world();
    world.replaced_and_settled();
    let jobs = world.jobs.clone();
    *world.host.on_shut_do.lock().unwrap() =
        Some(Box::new(move || jobs.store(true, Ordering::SeqCst)));
    assert!(matches!(
        world.at(20),
        Step::Waits {
            busy: Busy {
                dictation: true,
                ..
            },
            ..
        }
    ));
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![true]
    );
}

/// "Paste Last Transcript" inserts into the application in front, so a
/// window given back while it runs takes no focus from it.
#[test]
fn a_window_given_back_while_paste_last_inserts_takes_no_focus() {
    let world = world();
    world.replaced_and_settled();
    let work = world.work.clone();
    let guard = Mutex::new(None);
    let guard = Arc::new(guard);
    let kept = guard.clone();
    *world.host.on_shut_do.lock().unwrap() =
        Some(Box::new(move || *kept.lock().unwrap() = work.begin()));
    assert!(matches!(world.at(20), Step::Waits { .. }));
    assert_eq!(
        world.host.seen.lock().unwrap().reopened_with_focus,
        vec![false]
    );
}

/// Runs the looks as the app's thread does (`app_ports::package_replaced::
/// start`): a look at the clock's moment, which itself takes `look_takes`
/// and, where it shuts the window, what that takes; then
/// `Step::next_look` of sleep after it. Until the starter is told to stop,
/// or `for_at_most`.
fn run_looks(world: &World, look_takes: Duration, for_at_most: Duration) {
    let end = world.t0 + for_at_most;
    *world.host.clock.lock().unwrap() = Some(world.t0);
    loop {
        let now = world.host.clock.lock().unwrap().unwrap();
        if now > end || world.host.starter_stopped_at.lock().unwrap().is_some() {
            return;
        }
        *world.host.look_at.lock().unwrap() = Some(now);
        let step = world.replaced.look(now);
        let mut clock = world.host.clock.lock().unwrap();
        *clock = Some(clock.unwrap() + look_takes + step.next_look());
    }
}

/// The starters stop waiting for the old process `STARTERS_WAIT` after
/// they started: at the looks' real rhythm, with the window's answer
/// waited for up to its limit (`WINDOW_ANSWERS_WITHIN`) and beyond, and a
/// look's own time, a restart is given up, and its starter told, well before that,
/// whatever moment the looks fall on.
#[test]
fn at_the_looks_real_pace_a_restart_is_given_up_well_before_a_starter_stops_waiting() {
    const MARGIN: Duration = Duration::from_secs(10);
    let window = WINDOW_ANSWERS_WITHIN.as_millis() as u64;
    for shut_takes_ms in [0, 400, window - 100, window, window + 300] {
        for look_takes_ms in [0, 7, 250] {
            let world = world();
            world.on_disk(OnDisk::whole(NEW));
            *world.host.shut_takes.lock().unwrap() = Duration::from_millis(shut_takes_ms);
            run_looks(
                &world,
                Duration::from_millis(look_takes_ms),
                Duration::from_secs(600),
            );
            let started = world
                .host
                .starter_started_at
                .lock()
                .unwrap()
                .expect("started");
            let stopped = world
                .host
                .starter_stopped_at
                .lock()
                .unwrap()
                .expect("given up");
            let after = stopped - started;
            assert!(
                after + MARGIN <= STARTERS_WAIT,
                "window {shut_takes_ms} ms, look {look_takes_ms} ms: given up {after:?} \
                 after its starter started"
            );
        }
    }
}

// ---- read against round 8 ----

/// A host whose starter never starts and whose `waiting` reads what the
/// last look found from another thread, as the window's command on the
/// main thread does (`get_update_offer`) while the notice is told.
/// Per `waiting` call: the version told, and whether the read came back
/// while the look was telling.
type ToldReads = Arc<Mutex<Vec<(Option<String>, bool)>>>;

struct ReadsWhileTold {
    replaced: Arc<std::sync::OnceLock<Arc<Replaced>>>,
    told: ToldReads,
}

impl ReplacedHost for ReadsWhileTold {
    fn busy(&self) -> Busy {
        Busy::default()
    }
    fn waiting(&self, version: Option<&str>) {
        let replaced = self.replaced.get().unwrap().clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(replaced.last_seen_on_disk());
        });
        let read = receiver.recv_timeout(Duration::from_secs(2)).is_ok();
        self.told
            .lock()
            .unwrap()
            .push((version.map(str::to_owned), read));
    }
    fn not_restarting(&self, _version: &str) {}
    fn keep_note(&self, _note: Option<&RestartNote>) {}
    fn shut_window(&self) -> WindowShut {
        WindowShut::default()
    }
    fn window_used_since(&self, _since: Instant) -> bool {
        false
    }
    fn reopen_window(&self, _focus: bool) {}
    fn forget_stop(&self) {}
    fn start_restarter(&self) -> bool {
        false
    }
    fn stop_starter(&self) {}
    fn exit(&self) {}
}

/// The person was told to quit and open DanyWhere for `NEW`; a newer
/// version lies there, and the look takes that word away. It tells the
/// app so without the lock `last_seen_on_disk` and `app_ends` take, as
/// every other telling of the look does: a listener of the notice that
/// asks the main thread, which reads what the last look found or quits in
/// that moment, would wait for ever.
#[test]
fn the_word_to_reopen_is_taken_away_without_a_lock_the_main_thread_takes() {
    let cell = Arc::new(std::sync::OnceLock::new());
    let told = Arc::new(Mutex::new(Vec::new()));
    let disk = Disk(Arc::new(Mutex::new(OnDisk::whole(NEW))));
    let replaced = Arc::new(Replaced::new(
        RUNNING,
        None,
        disk.clone(),
        DictationGate::new(PhaseBoard::default(), AppWork::default(), || false),
        ReadsWhileTold {
            replaced: cell.clone(),
            told: told.clone(),
        },
    ));
    cell.set(replaced.clone()).ok().unwrap();
    let t0 = Instant::now();
    let mut at = 0;
    let mut refused = false;
    while !refused {
        assert!(at < 3600, "never given up for good");
        refused = replaced.look(t0 + Duration::from_secs(at)) == Step::Refused(NEW.into());
        at += 5;
    }
    assert_eq!(*told.lock().unwrap(), vec![], "nothing waited so far");
    *disk.0.lock().unwrap() = OnDisk::whole("0.13.0");
    let step = replaced.look(t0 + Duration::from_secs(at));
    assert_eq!(step, Step::Settling("0.13.0".into()));
    assert_eq!(
        *told.lock().unwrap(),
        vec![(None, true)],
        "the word was taken away while the look held the lock the main thread reads under"
    );
}

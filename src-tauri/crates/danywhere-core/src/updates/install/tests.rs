//! The installer against a made-up updater (`FakePackage`), the real
//! coordinator's board and a made-up queue of History's jobs.

use super::*;
use crate::transcription_coordinator::{DictationPhase, FlowStep, PhaseBoard};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

mod choice;

const SHOWN: &str = "0.11.0";
const WITHIN: Duration = Duration::from_secs(5);

const RECORDING: DictationPhase = DictationPhase::Recording {
    locked: false,
    shown: true,
};
const TRANSCRIBING: DictationPhase = DictationPhase::Processing {
    step: FlowStep::Transcribing,
    cancelled: false,
};
const POST_PROCESSING: DictationPhase = DictationPhase::Processing {
    step: FlowStep::PostProcessing,
    cancelled: false,
};

type Hook = Box<dyn Fn() + Send + Sync>;

/// What the made-up updater does; each call is noted in `calls`.
struct Script {
    found: Result<Option<String>, Failure>,
    chunks: Vec<(u64, Option<u64>)>,
    loaded: Result<(), Failure>,
    installed: Result<(), Failure>,
    ends_process: bool,
    /// Runs as the loading's last step, before it returns.
    at_load_end: Option<Hook>,
    /// Runs while the files are replaced.
    while_installing: Option<Hook>,
    /// Runs while the windows save what is typed in them.
    while_saving: Option<Hook>,
    /// `find` panics, as a bug in the updater would.
    find_panics: bool,
    /// The version of the package on disk, where another way (Homebrew,
    /// apt) replaced it meanwhile.
    on_disk: Option<String>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            found: Ok(Some(SHOWN.into())),
            chunks: vec![(1024 * 1024, Some(4 * 1024 * 1024)); 4],
            loaded: Ok(()),
            installed: Ok(()),
            ends_process: false,
            at_load_end: None,
            while_installing: None,
            while_saving: None,
            find_panics: false,
            on_disk: None,
        }
    }
}

struct FakePackage {
    script: Arc<Mutex<Script>>,
    calls: Arc<Mutex<Vec<String>>>,
    /// The last call before each time the windows were asked to save.
    saved_after: Arc<Mutex<Vec<String>>>,
    /// What `remember` was told, in order.
    remembered: Arc<Mutex<Vec<Option<QuitWish>>>>,
    /// While set, each chunk waits for a word on it.
    chunk_gate: Mutex<Option<mpsc::Receiver<()>>>,
}

impl FakePackage {
    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
    }
}

impl UpdatePackage for FakePackage {
    fn find(&self) -> Result<Option<String>, Failure> {
        self.note("find".into());
        if self.script().find_panics {
            panic!("a bug in the updater");
        }
        self.script().found.clone()
    }

    fn load(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), Failure> {
        self.note(format!("load {version}"));
        let chunks = self.script().chunks.clone();
        let mut received = 0;
        for (chunk, total) in chunks {
            if let Some(gate) = &*self
                .chunk_gate
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
            {
                let _ = gate.recv_timeout(WITHIN);
            }
            received += chunk;
            progress(received, total);
        }
        if let Some(hook) = &self.script().at_load_end {
            hook();
        }
        self.script().loaded.clone()
    }

    fn install(&self, restart_after: bool) -> Result<(), Failure> {
        self.note(format!("install restart_after={restart_after}"));
        if let Some(hook) = &self.script().while_installing {
            hook();
        }
        self.script().installed.clone()
    }

    fn install_ends_process(&self) -> bool {
        self.script().ends_process
    }

    fn save_fields(&self) {
        let last = self
            .calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .last()
            .cloned();
        self.saved_after
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(last.unwrap_or_default());
        if let Some(hook) = &self.script().while_saving {
            hook();
        }
    }

    fn restart(&self) {
        self.note("restart".into());
    }

    fn version_on_disk(&self) -> Option<String> {
        self.script().on_disk.clone()
    }

    fn remember(&self, wish: Option<&QuitWish>) {
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(wish.cloned());
    }
}

/// What the windows are told, in order; `at_loaded` runs once, when they
/// hear that a version to be installed at once is loaded.
#[derive(Default, Clone)]
struct Told(Arc<Mutex<Vec<UpdateLoad>>>, Arc<Mutex<Option<Hook>>>);

impl LoadSink for Told {
    fn changed(&self, load: &UpdateLoad) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(load.clone());
        if matches!(
            load,
            UpdateLoad::Loaded {
                when: InstallWhen::AfterDictation,
                ..
            }
        ) {
            let hook = self.1.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(hook) = hook {
                hook();
            }
        }
    }
}

struct Run {
    installer: UpdateInstaller,
    board: PhaseBoard,
    jobs: Arc<AtomicBool>,
    work: AppWork,
    script: Arc<Mutex<Script>>,
    calls: Arc<Mutex<Vec<String>>>,
    saved_after: Arc<Mutex<Vec<String>>>,
    remembered: Arc<Mutex<Vec<Option<QuitWish>>>>,
    told: Told,
    /// Lets one chunk of a gated loading in.
    next_chunk: Option<mpsc::Sender<()>>,
}

fn run_with(script: Script, gated: bool) -> Run {
    let board = PhaseBoard::default();
    let jobs = Arc::new(AtomicBool::new(false));
    let script = Arc::new(Mutex::new(script));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let saved_after = Arc::new(Mutex::new(Vec::new()));
    let remembered = Arc::new(Mutex::new(Vec::new()));
    let work = AppWork::default();
    let told = Told::default();
    let (next_chunk, chunk_gate) = if gated {
        let (tx, rx) = mpsc::channel();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };
    let jobs_seen = jobs.clone();
    let installer = UpdateInstaller::new(
        FakePackage {
            script: script.clone(),
            calls: calls.clone(),
            saved_after: saved_after.clone(),
            remembered: remembered.clone(),
            chunk_gate: Mutex::new(chunk_gate),
        },
        DictationGate::new(board.clone(), work.clone(), move || {
            jobs_seen.load(Ordering::SeqCst)
        }),
        told.clone(),
    );
    Run {
        installer,
        board,
        jobs,
        work,
        script,
        calls,
        saved_after,
        remembered,
        told,
        next_chunk,
    }
}

fn run(script: Script) -> Run {
    run_with(script, false)
}

impl Run {
    fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn remembered(&self) -> Vec<Option<QuitWish>> {
        self.remembered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn told(&self) -> Vec<UpdateLoad> {
        self.told
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Waits until the installer's state passes `wanted`.
    fn until(&self, what: &str, wanted: impl Fn(&UpdateLoad) -> bool) -> UpdateLoad {
        let start = Instant::now();
        loop {
            let now = self.installer.now();
            if wanted(&now) {
                return now;
            }
            assert!(
                start.elapsed() < WITHIN,
                "never {what}; now {now:?}, calls {:?}",
                self.calls()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the updater got exactly the calls `expected`. A state
    /// is told before the call that follows it (the window shows
    /// "restarting" before the restart is asked for), so a test that saw
    /// the state waits for the call rather than reading the calls at once.
    fn until_calls(&self, expected: &[&str], why: &str) {
        let start = Instant::now();
        loop {
            let calls = self.calls();
            if calls == expected {
                return;
            }
            assert!(
                start.elapsed() < WITHIN,
                "{why}: calls never {expected:?}; now {calls:?}, state {:?}",
                self.installer.now()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the last wish told to `remember` is `last`: the loading
    /// keeps it after it told "loaded".
    fn until_remembered(&self, last: Option<QuitWish>, why: &str) {
        let start = Instant::now();
        loop {
            let remembered = self.remembered();
            if remembered.last() == Some(&last) {
                return;
            }
            assert!(
                start.elapsed() < WITHIN,
                "{why}: never remembered {last:?} last; now {remembered:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The installer stays as it is for a while (no restart sneaks in).
    fn stays(&self, load: &UpdateLoad) {
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(&self.installer.now(), load, "calls {:?}", self.calls());
    }

    /// The dictation's phase changes as the coordinator publishes it,
    /// and an end tells the installer as the app does.
    fn phase(&self, phase: DictationPhase) {
        self.board.publish(phase);
        if phase == DictationPhase::Idle {
            self.installer.dictation_ended();
        }
    }

    fn chunk(&self) {
        if let Some(next) = &self.next_chunk {
            next.send(()).expect("loading waits");
        }
    }
}

fn waiting(installed: bool) -> UpdateLoad {
    UpdateLoad::WaitingForDictation {
        version: SHOWN.into(),
        installed,
    }
}

fn restarting() -> UpdateLoad {
    UpdateLoad::Restarting {
        version: SHOWN.into(),
        when: InstallWhen::AfterDictation,
    }
}

/// Installed as DanyWhere quits: no new start follows.
fn quitting_with_it() -> UpdateLoad {
    UpdateLoad::Restarting {
        version: SHOWN.into(),
        when: InstallWhen::AtQuit,
    }
}

fn failure(reason: InstallFailure) -> Failure {
    Failure::new(reason, format!("{reason:?} from the updater"))
}

// ---- 1. two steps: loading goes on while somebody dictates -------------

#[test]
fn loading_goes_on_while_a_dictation_records_and_is_worked_on() {
    let run = run_with(Script::default(), true);
    run.phase(RECORDING);
    assert_eq!(
        run.installer
            .begin(InstallWhen::AfterDictation, Some(SHOWN.into())),
        Begun::Started
    );
    for phase in [
        RECORDING,
        TRANSCRIBING,
        POST_PROCESSING,
        DictationPhase::Inserting,
    ] {
        run.phase(phase);
        run.chunk();
    }
    assert_eq!(
        run.until("waiting", |l| *l == waiting(false)),
        waiting(false)
    );
    assert_eq!(
        run.calls(),
        vec!["find", "load 0.11.0"],
        "nothing installed"
    );
}

#[test]
fn the_progress_can_be_asked_for_at_any_time() {
    let run = run_with(Script::default(), true);
    run.installer.begin(InstallWhen::AtQuit, None);
    run.chunk();
    let first = UpdateLoad::Loading {
        version: SHOWN.into(),
        received_kb: 1024,
        percent: Some(25),
        when: InstallWhen::AtQuit,
    };
    assert_eq!(run.until("a quarter", |l| *l == first), first);
    // A window opened again asks, and gets the same.
    assert_eq!(run.installer.clone().now(), first);
    run.chunk();
    run.chunk();
    run.chunk();
    run.until("loaded", |l| matches!(l, UpdateLoad::Loaded { .. }));
    let percents: Vec<_> = run
        .told()
        .into_iter()
        .filter_map(|l| match l {
            UpdateLoad::Loading { percent, .. } => Some(percent),
            _ => None,
        })
        .collect();
    assert_eq!(
        percents,
        vec![None, Some(25), Some(50), Some(75), Some(100)],
        "told once per step"
    );
}

#[test]
fn a_size_the_server_doesnt_say_is_told_per_megabyte() {
    let run = run(Script {
        chunks: vec![(256 * 1024, None); 8],
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| matches!(l, UpdateLoad::Loaded { .. }));
    let kb: Vec<_> = run
        .told()
        .into_iter()
        .filter_map(|l| match l {
            UpdateLoad::Loading {
                received_kb,
                percent: None,
                ..
            } => Some(received_kb),
            _ => None,
        })
        .collect();
    assert_eq!(kb, vec![0, 256, 1024, 2048]);
}

// ---- 2. installing and the restart wait for the end of a dictation ------

#[test]
fn installing_waits_for_the_dictation_to_end_and_restarts_after_it() {
    let run = run(Script::default());
    run.phase(TRANSCRIBING);
    run.installer
        .begin(InstallWhen::AfterDictation, Some(SHOWN.into()));
    run.until("waiting", |l| *l == waiting(false));
    for phase in [POST_PROCESSING, DictationPhase::Inserting] {
        run.phase(phase);
        run.stays(&waiting(false));
    }
    run.phase(DictationPhase::Idle);
    assert_eq!(
        run.until("restarting", |l| *l == restarting()),
        restarting()
    );
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "installed once, then the restart",
    );
    assert!(run.board.starts_held(), "no start after the restart began");
}

#[test]
fn a_dictation_that_begins_as_the_loading_ends_goes_first() {
    let run = run(Script::default());
    let board = run.board.clone();
    run.script.lock().unwrap().at_load_end = Some(Box::new(move || {
        board.publish(DictationPhase::Starting);
    }));
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    run.stays(&waiting(false));
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
    run.phase(RECORDING);
    run.phase(DictationPhase::Idle);
    run.until("restarting", |l| *l == restarting());
}

#[test]
fn a_dictation_that_begins_between_installed_and_restart_ends_first() {
    let run = run(Script::default());
    let board = run.board.clone();
    run.script.lock().unwrap().while_installing = Some(Box::new(move || {
        board.publish(DictationPhase::Starting);
        board.publish(RECORDING);
    }));
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting to restart", |l| *l == waiting(true));
    run.stays(&waiting(true));
    assert!(!run.calls().contains(&"restart".to_string()));
    assert!(!run.board.starts_held(), "the dictation goes on");
    run.phase(TRANSCRIBING);
    run.phase(DictationPhase::Inserting);
    run.stays(&waiting(true));
    run.phase(DictationPhase::Idle);
    run.until("restarting", |l| *l == restarting());
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "installed once, then the restart",
    );
}

/// A field with the cursor in a window that isn't in front saves only when
/// it is asked to; asked right before the process ends, it holds nothing
/// typed later.
#[test]
fn the_windows_save_what_is_typed_right_before_the_process_ends() {
    const INSTALLED: &str = "install restart_after=true";
    for (ends_process, asked_after) in [
        (false, vec![INSTALLED]),
        // Before the installer, which ends the process; should it come
        // back, as this one does, the restart asks once more.
        (true, vec!["load 0.11.0", INSTALLED]),
    ] {
        let run = run(Script {
            ends_process,
            ..Script::default()
        });
        run.installer.begin(InstallWhen::AfterDictation, None);
        run.until_calls(
            &["find", "load 0.11.0", INSTALLED, "restart"],
            "installed, then the restart",
        );
        assert_eq!(*run.saved_after.lock().unwrap(), asked_after);
    }
}

#[test]
fn a_quit_while_the_windows_save_ends_the_app_and_nothing_starts_it_again() {
    let run = run(Script::default());
    let (hook, saving, go_on) = held_hook();
    run.script.lock().unwrap().while_saving = Some(hook);
    run.installer.begin(InstallWhen::AfterDictation, None);
    saving.recv_timeout(WITHIN).expect("the windows are asked");
    let quits = run.installer.clone();
    let quit = std::thread::spawn(move || quits.at_quit());
    let start = Instant::now();
    while !run.installer.quitting() {
        assert!(start.elapsed() < WITHIN, "never quitting");
        std::thread::sleep(Duration::from_millis(5));
    }
    go_on.send(()).unwrap();
    assert!(!quit.join().unwrap(), "the version is installed already");
    run.stays(&restarting());
    assert!(!run.calls().contains(&"restart".to_string()));
}

#[test]
fn where_installing_ends_the_process_starts_are_held_from_its_beginning() {
    let run = run(Script {
        ends_process: true,
        ..Script::default()
    });
    let board = run.board.clone();
    let refused = Arc::new(AtomicBool::new(false));
    let seen = refused.clone();
    run.script.lock().unwrap().while_installing = Some(Box::new(move || {
        // A press while the installer starts: the coordinator can't
        // publish its start.
        seen.store(board.starts_held(), Ordering::SeqCst);
    }));
    run.phase(RECORDING);
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    run.phase(DictationPhase::Idle);
    run.until("restarting", |l| *l == restarting());
    assert!(refused.load(Ordering::SeqCst), "held while installing");
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "installed once, then the restart",
    );
}

#[test]
fn historys_jobs_are_waited_for_too() {
    let run = run(Script::default());
    run.jobs.store(true, Ordering::SeqCst);
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    run.stays(&waiting(false));
    run.jobs.store(false, Ordering::SeqCst);
    // Nobody tells the installer of a job's end: it looks again by itself.
    run.until("restarting", |l| *l == restarting());
}

#[test]
fn the_gate_holds_only_without_a_dictation_or_a_job() {
    let board = PhaseBoard::default();
    let jobs = Arc::new(AtomicBool::new(false));
    let seen = jobs.clone();
    let gate = DictationGate::new(board.clone(), AppWork::default(), move || {
        seen.load(Ordering::SeqCst)
    });
    board.publish(DictationPhase::Inserting);
    assert!(!gate.idle());
    assert!(!gate.hold_if_idle());
    assert!(!board.starts_held());
    board.publish(DictationPhase::Idle);
    jobs.store(true, Ordering::SeqCst);
    assert!(!gate.idle());
    assert!(!gate.hold_if_idle());
    assert!(!board.starts_held(), "a job: nothing held");
    jobs.store(false, Ordering::SeqCst);
    assert!(gate.idle());
    assert!(gate.hold_if_idle());
    assert!(board.starts_held());
    gate.release();
    assert!(!board.starts_held());
}

// ---- 3. "at the next start": installed when DanyWhere quits ------------

#[test]
fn at_the_next_start_keeps_it_loaded_and_installs_it_at_quit_without_a_restart() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    let loaded = UpdateLoad::Loaded {
        version: SHOWN.into(),
        when: InstallWhen::AtQuit,
        failed_before: None,
    };
    run.until("loaded", |l| *l == loaded);
    run.phase(RECORDING);
    run.phase(DictationPhase::Idle);
    run.stays(&loaded);
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
    assert!(run.installer.at_quit());
    assert_eq!(
        run.calls(),
        vec!["find", "load 0.11.0", "install restart_after=false"]
    );
    assert!(run.board.starts_held(), "the app ends: nothing begins");
}

#[test]
fn a_quit_with_nothing_loaded_installs_nothing() {
    let run = run(Script::default());
    assert!(!run.installer.at_quit());
    assert!(run.calls().is_empty());
}

#[test]
fn a_quit_while_half_loaded_installs_nothing() {
    let run = run_with(Script::default(), true);
    run.installer.begin(InstallWhen::AtQuit, None);
    run.chunk();
    run.until("loading", |l| {
        matches!(
            l,
            UpdateLoad::Loading {
                percent: Some(25),
                ..
            }
        )
    });
    assert!(!run.installer.at_quit(), "half loaded");
    for _ in 0..3 {
        run.chunk();
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
}

#[test]
fn choosing_the_next_start_while_waiting_for_a_dictation_installs_at_quit() {
    let run = run(Script::default());
    run.phase(RECORDING);
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    assert_eq!(
        run.installer.begin(InstallWhen::AtQuit, None),
        Begun::AlreadyUnderWay
    );
    let loaded = UpdateLoad::Loaded {
        version: SHOWN.into(),
        when: InstallWhen::AtQuit,
        failed_before: None,
    };
    run.until("loaded for the quit", |l| *l == loaded);
    run.phase(DictationPhase::Idle);
    run.stays(&loaded);
    assert!(run.installer.at_quit());
    assert!(!run.calls().contains(&"restart".to_string()));
}

#[test]
fn now_after_the_next_start_was_chosen_installs_after_the_dictation() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| matches!(l, UpdateLoad::Loaded { .. }));
    run.phase(RECORDING);
    assert_eq!(
        run.installer.begin(InstallWhen::AfterDictation, None),
        Begun::Started
    );
    run.until("waiting", |l| *l == waiting(false));
    run.phase(DictationPhase::Idle);
    run.until("restarting", |l| *l == restarting());
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "the package that is here, without another look",
    );
}

#[test]
fn a_still_newer_version_replaces_the_one_loaded_for_the_quit() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| matches!(l, UpdateLoad::Loaded { .. }));
    run.script.lock().unwrap().found = Ok(Some("0.11.1".into()));
    run.installer.begin(InstallWhen::AtQuit, None);
    let newer = UpdateLoad::Loaded {
        version: "0.11.1".into(),
        when: InstallWhen::AtQuit,
        failed_before: None,
    };
    run.until("the newer loaded", |l| *l == newer);
    assert!(run.installer.at_quit());
    assert_eq!(
        run.calls().last().map(String::as_str),
        Some("install restart_after=false")
    );
}

// The choice stands beside the loading's progress too, so it may come in the
// moment between "loaded" and the installing.
#[test]
fn the_next_start_chosen_as_the_loading_ends_installs_at_the_quit() {
    let run = run(Script::default());
    let asking = run.installer.clone();
    *run.told.1.lock().unwrap() = Some(Box::new(move || {
        asking.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    }));
    run.installer
        .begin(InstallWhen::AfterDictation, Some(SHOWN.into()));
    run.until("kept for the quit", |l| *l == loaded_for_quit(SHOWN, None));
    run.until_remembered(Some(QuitWish::new(SHOWN)), "outlives a shutdown");
    run.stays(&loaded_for_quit(SHOWN, None));
    assert_eq!(run.told().last(), Some(&loaded_for_quit(SHOWN, None)));
    assert!(run.installer.at_quit());
    run.until_calls(
        &["find", "load 0.11.0", "install restart_after=false"],
        "installed at the Quit alone",
    );
}

// The windows say what the loading leads to, and the choice may change in
// both directions while it runs.
#[test]
fn the_choice_changed_while_it_loads_is_told_at_once_and_holds() {
    use InstallWhen::{AfterDictation, AtQuit};
    for (first, then) in [(AfterDictation, AtQuit), (AtQuit, AfterDictation)] {
        let run = run_with(Script::default(), true);
        run.installer.begin(first, Some(SHOWN.into()));
        let quarter = |when| UpdateLoad::Loading {
            version: SHOWN.into(),
            received_kb: 1024,
            percent: Some(25),
            when,
        };
        run.chunk();
        run.until("a quarter", |l| *l == quarter(first));
        assert_eq!(
            run.installer.begin(then, Some(SHOWN.into())),
            Begun::AlreadyUnderWay
        );
        assert_eq!(run.installer.now(), quarter(then));
        assert_eq!(run.told().last(), Some(&quarter(then)));
        for _ in 0..3 {
            run.chunk();
        }
        if then == AtQuit {
            run.until("kept", |l| *l == loaded_for_quit(SHOWN, None));
            run.until_remembered(Some(QuitWish::new(SHOWN)), "outlives a shutdown");
            run.stays(&loaded_for_quit(SHOWN, None));
        } else {
            run.until("restarting", |l| *l == restarting());
        }
        assert_eq!(
            run.calls().iter().filter(|c| c.starts_with("load")).count(),
            1,
            "loaded once"
        );
    }
}

#[test]
fn installing_at_the_quit_is_told_as_the_end_without_a_new_start() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert!(run.installer.at_quit());
    let told = run.told();
    assert_eq!(
        told[told.len() - 2..],
        [
            UpdateLoad::Installing {
                version: SHOWN.into(),
                when: InstallWhen::AtQuit,
            },
            quitting_with_it(),
        ]
    );
}

// ---- 4. it fails without harm ------------------------------------------

#[test]
fn each_failure_leaves_the_installed_version_and_says_why() {
    let cases = [
        ("no connection", InstallFailure::Offline, "find"),
        ("signature", InstallFailure::Signature, "load"),
        ("stalled", InstallFailure::Stalled, "load"),
        ("disk full", InstallFailure::DiskFull, "load"),
        (
            "password refused",
            InstallFailure::PasswordRefused,
            "install",
        ),
        (
            "disk full while installing",
            InstallFailure::DiskFull,
            "install",
        ),
    ];
    for (case, reason, at) in cases {
        let mut script = Script::default();
        match at {
            "find" => script.found = Err(failure(reason)),
            "load" => script.loaded = Err(failure(reason)),
            _ => script.installed = Err(failure(reason)),
        }
        let run = run(script);
        run.installer.begin(InstallWhen::AfterDictation, None);
        let failed = run.until(case, |l| matches!(l, UpdateLoad::Failed { .. }));
        assert_eq!(
            failed,
            UpdateLoad::Failed {
                version: (at != "find").then(|| SHOWN.to_string()),
                reason,
                detail: format!("{reason:?} from the updater"),
            },
            "{case}"
        );
        run.stays(&failed);
        assert!(!run.calls().contains(&"restart".to_string()), "{case}");
        assert!(!run.board.starts_held(), "{case}: dictations go on");
        // Trying again begins anew.
        run.script.lock().unwrap().found = Ok(Some(SHOWN.into()));
        run.script.lock().unwrap().loaded = Ok(());
        run.script.lock().unwrap().installed = Ok(());
        assert_eq!(
            run.installer.begin(InstallWhen::AfterDictation, None),
            Begun::Started,
            "{case}"
        );
        run.until("restarting", |l| *l == restarting());
        assert_eq!(
            run.calls().iter().filter(|c| *c == "find").count(),
            2,
            "{case}"
        );
    }
}

#[test]
fn a_failed_install_that_held_starts_lets_them_go_again() {
    let run = run(Script {
        ends_process: true,
        installed: Err(failure(InstallFailure::Other)),
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("failed", |l| matches!(l, UpdateLoad::Failed { .. }));
    assert!(!run.board.starts_held());
}

#[test]
fn a_failure_at_quit_is_told_and_installs_nothing_more() {
    let run = run(Script {
        installed: Err(failure(InstallFailure::PasswordRefused)),
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| matches!(l, UpdateLoad::Loaded { .. }));
    assert!(!run.installer.at_quit());
    assert!(matches!(
        run.installer.now(),
        UpdateLoad::Failed {
            reason: InstallFailure::PasswordRefused,
            ..
        }
    ));
    assert!(!run.installer.at_quit(), "once");
}

// ---- 5. only one at a time ----------------------------------------------

#[test]
fn a_second_ask_while_one_runs_starts_nothing() {
    let run = run_with(Script::default(), true);
    assert_eq!(
        run.installer.begin(InstallWhen::AfterDictation, None),
        Begun::Started
    );
    let other_window = run.installer.clone();
    let asks: Vec<_> = (0..4)
        .map(|_| {
            let installer = other_window.clone();
            std::thread::spawn(move || installer.begin(InstallWhen::AfterDictation, None))
        })
        .collect();
    for ask in asks {
        assert_eq!(ask.join().unwrap(), Begun::AlreadyUnderWay);
    }
    for _ in 0..4 {
        run.chunk();
    }
    run.until("restarting", |l| *l == restarting());
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "installed once, then the restart",
    );
}

// ---- which version ------------------------------------------------------

#[test]
fn a_version_newer_than_the_one_shown_is_reported_not_loaded() {
    let run = run(Script {
        found: Ok(Some("0.11.1".into())),
        ..Script::default()
    });
    run.installer
        .begin(InstallWhen::AfterDictation, Some(SHOWN.into()));
    let newer = UpdateLoad::NewerThanShown {
        shown: SHOWN.into(),
        found: "0.11.1".into(),
    };
    assert_eq!(run.until("newer", |l| *l == newer), newer);
    assert_eq!(run.calls(), vec!["find"]);
    // Asked again for what it found, it loads that.
    run.installer
        .begin(InstallWhen::AfterDictation, Some("0.11.1".into()));
    run.until("restarting", |l| matches!(l, UpdateLoad::Restarting { .. }));
}

#[test]
fn nothing_newer_loads_nothing() {
    let run = run(Script {
        found: Ok(None),
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("idle", |l| *l == UpdateLoad::Idle);
    run.stays(&UpdateLoad::Idle);
    assert_eq!(run.calls(), vec!["find"]);
}

#[test]
fn a_loading_that_stalls_half_way_fails_and_a_new_try_loads_it_from_the_start() {
    // Half the package came, then the updater gave up on a silent line.
    let run = run(Script {
        chunks: vec![(1024 * 1024, Some(4 * 1024 * 1024)); 2],
        loaded: Err(failure(InstallFailure::Stalled)),
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    let failed = run.until("failed", |l| matches!(l, UpdateLoad::Failed { .. }));
    assert_eq!(
        failed,
        UpdateLoad::Failed {
            version: Some(SHOWN.into()),
            reason: InstallFailure::Stalled,
            detail: "Stalled from the updater".into(),
        }
    );
    // The window saw it at half, then the failure: no longer "loading".
    let told = run.told();
    let half = told.iter().position(|l| {
        matches!(
            l,
            UpdateLoad::Loading {
                percent: Some(50),
                ..
            }
        )
    });
    assert!(half.is_some(), "{told:?}");
    assert_eq!(told.last(), Some(&failed));
    assert!(!failed.under_way(), "a new ask may begin");
    run.stays(&failed);
    // Nothing half-loaded waits for the Quit or a restart.
    assert!(
        run.remembered().iter().all(Option::is_none),
        "no wish kept for the Quit: {:?}",
        run.remembered()
    );
    assert!(!run.calls().iter().any(|c| c.starts_with("install")));
    assert!(!run.board.starts_held(), "dictations go on");
    // Trying again looks and loads anew, and this time it comes whole.
    {
        let mut script = run.script.lock().unwrap();
        script.chunks = vec![(1024 * 1024, Some(4 * 1024 * 1024)); 4];
        script.loaded = Ok(());
    }
    assert_eq!(
        run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into())),
        Begun::Started
    );
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert_eq!(
        run.calls(),
        vec![
            "find".to_string(),
            format!("load {SHOWN}"),
            "find".to_string(),
            format!("load {SHOWN}"),
        ]
    );
}

#[test]
fn the_window_reads_each_state_by_its_name() {
    let json = |load: UpdateLoad| serde_json::to_value(load).unwrap();
    assert_eq!(json(UpdateLoad::Idle), serde_json::json!({"state": "idle"}));
    assert_eq!(
        json(UpdateLoad::Loading {
            version: SHOWN.into(),
            received_kb: 3,
            percent: Some(7),
            when: InstallWhen::AtQuit,
        }),
        serde_json::json!({"state": "loading", "version": SHOWN, "received_kb": 3, "percent": 7, "when": "at_quit"})
    );
    assert_eq!(
        json(UpdateLoad::Failed {
            version: None,
            reason: InstallFailure::PasswordRefused,
            detail: "x".into()
        }),
        serde_json::json!({"state": "failed", "version": null, "reason": "password_refused", "detail": "x"})
    );
    assert_eq!(
        serde_json::to_value(InstallFailure::Stalled).unwrap(),
        serde_json::json!("stalled")
    );
}

// ---- review of 7da6e296c ------------------------------------------------

fn loaded_for_quit(version: &str, failed_before: Option<InstallFailure>) -> UpdateLoad {
    UpdateLoad::Loaded {
        version: version.into(),
        when: InstallWhen::AtQuit,
        failed_before,
    }
}

/// A hook that waits until `release` says go, and says it began.
fn held_hook() -> (Hook, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (began_tx, began) = mpsc::channel();
    let (release, release_rx) = mpsc::channel::<()>();
    let release_rx = Mutex::new(release_rx);
    let hook: Hook = Box::new(move || {
        let _ = began_tx.send(());
        let _ = release_rx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(WITHIN);
    });
    (hook, began, release)
}

// 1. A Quit while it installs waits for the end, and a second does nothing.
#[test]
fn a_quit_while_it_installs_waits_for_the_end_and_doesnt_restart() {
    let run = run(Script::default());
    let (hook, began, release) = held_hook();
    run.script.lock().unwrap().while_installing = Some(hook);
    run.installer.begin(InstallWhen::AfterDictation, None);
    began.recv_timeout(WITHIN).expect("installing began");
    let quitting = run.installer.clone();
    let quit = std::thread::spawn(move || quitting.at_quit());
    std::thread::sleep(Duration::from_millis(150));
    assert!(!quit.is_finished(), "the Quit waits for the install");
    release.send(()).unwrap();
    assert!(!quit.join().unwrap(), "nothing more to install at the Quit");
    run.until("over", |l| *l == quitting_with_it());
    run.stays(&quitting_with_it());
    assert_eq!(
        run.calls(),
        vec!["find", "load 0.11.0", "install restart_after=true"],
        "installed once, and the Quit ends the app instead of a restart"
    );
}

#[test]
fn a_second_quit_installs_nothing_more() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert!(run.installer.at_quit());
    assert!(!run.installer.at_quit());
    assert_eq!(
        run.calls()
            .iter()
            .filter(|c| c.starts_with("install"))
            .count(),
        1
    );
    assert_eq!(
        run.installer.begin(InstallWhen::AfterDictation, None),
        Begun::Quitting,
        "nothing begins once DanyWhere quits"
    );
}

// 4. Installing at the Quit holds new dictations off before it begins.
#[test]
fn installing_at_the_quit_holds_new_starts_off_first() {
    for phase in [DictationPhase::Idle, RECORDING] {
        let run = run(Script::default());
        let board = run.board.clone();
        let work = run.work.clone();
        let held = Arc::new(AtomicBool::new(false));
        let seen = held.clone();
        run.script.lock().unwrap().while_installing = Some(Box::new(move || {
            seen.store(
                board.starts_held() && work.begin().is_none(),
                Ordering::SeqCst,
            );
        }));
        run.installer.begin(InstallWhen::AtQuit, None);
        run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
        run.phase(phase);
        assert!(run.installer.at_quit());
        assert!(
            held.load(Ordering::SeqCst),
            "{phase:?}: no start and no work while the password question is open"
        );
    }
}

// 3. "At the next start" is kept on disk, with why a Quit failed.
#[test]
fn the_wish_for_the_next_start_is_kept_and_let_go_once_installed() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    run.until_remembered(Some(QuitWish::new(SHOWN)), "kept once loaded");
    assert!(run.installer.at_quit());
    assert_eq!(
        run.remembered().last(),
        Some(&None),
        "let go once installed"
    );
}

#[test]
fn a_quit_that_fails_keeps_why_for_the_next_start() {
    let run = run(Script {
        installed: Err(failure(InstallFailure::PackageInstaller)),
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    run.until_remembered(Some(QuitWish::new(SHOWN)), "kept once loaded");
    assert!(!run.installer.at_quit());
    assert_eq!(
        run.remembered().last(),
        Some(&Some(QuitWish {
            version: SHOWN.into(),
            failed: Some(InstallFailure::PackageInstaller),
            tried_at_start: false,
        }))
    );
}

#[test]
fn choosing_the_quit_while_waiting_keeps_the_wish_too() {
    let run = run(Script::default());
    run.phase(RECORDING);
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert_eq!(run.remembered().last(), Some(&Some(QuitWish::new(SHOWN))));
}

#[test]
fn what_a_start_does_with_the_wish_it_finds() {
    let wish = QuitWish::new("0.11.0");
    let cases = [
        (None, "0.10.1", false, AtStart::Nothing),
        (
            Some(wish.clone()),
            "0.10.1",
            false,
            AtStart::InstallNow(wish.clone()),
        ),
        (Some(wish.clone()), "0.11.0", false, AtStart::Forget),
        (Some(wish.clone()), "0.11.1", false, AtStart::Forget),
        (
            Some(wish.clone()),
            "0.10.1",
            true,
            AtStart::WaitAsLoaded(wish.clone()),
        ),
        (
            Some(QuitWish {
                failed: Some(InstallFailure::DiskFull),
                ..wish.clone()
            }),
            "0.10.1",
            false,
            AtStart::WaitAsLoaded(QuitWish {
                failed: Some(InstallFailure::DiskFull),
                ..wish.clone()
            }),
        ),
        (
            Some(QuitWish {
                tried_at_start: true,
                ..wish.clone()
            }),
            "0.10.1",
            false,
            AtStart::WaitAsLoaded(QuitWish {
                tried_at_start: true,
                failed: Some(InstallFailure::Other),
                ..wish.clone()
            }),
        ),
        (
            Some(QuitWish::new("not a version")),
            "0.10.1",
            false,
            AtStart::Forget,
        ),
    ];
    for (found, running, asks_password, expected) in cases {
        assert_eq!(
            at_start(found.clone(), running, asks_password),
            expected,
            "{found:?} on {running}, password {asks_password}"
        );
    }
}

#[test]
fn a_start_notes_its_try_before_it_installs_so_it_never_comes_round_again() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let remembered = Arc::new(Mutex::new(Vec::new()));
    let tried_before_install = Arc::new(AtomicBool::new(false));
    let seen = (remembered.clone(), tried_before_install.clone());
    let package = FakePackage {
        script: Arc::new(Mutex::new(Script {
            installed: Err(failure(InstallFailure::DiskFull)),
            while_installing: Some(Box::new(move || {
                let noted: Option<QuitWish> = seen.0.lock().unwrap().last().cloned().flatten();
                seen.1
                    .store(noted.is_some_and(|w| w.tried_at_start), Ordering::SeqCst);
            })),
            ..Script::default()
        })),
        calls: calls.clone(),
        saved_after: Arc::default(),
        remembered: remembered.clone(),
        chunk_gate: Mutex::new(None),
    };
    let waits = install_at_start(&package, QuitWish::new(SHOWN)).unwrap_err();
    assert!(tried_before_install.load(Ordering::SeqCst));
    assert_eq!(
        waits,
        QuitWish {
            version: SHOWN.into(),
            failed: Some(InstallFailure::DiskFull),
            tried_at_start: true
        }
    );
    assert_eq!(
        remembered.lock().unwrap().last(),
        Some(&Some(waits.clone()))
    );
    assert_eq!(
        at_start(Some(waits), "0.10.1", false),
        AtStart::WaitAsLoaded(QuitWish {
            version: SHOWN.into(),
            failed: Some(InstallFailure::DiskFull),
            tried_at_start: true
        }),
        "not once more"
    );
    assert_eq!(*calls.lock().unwrap(), vec!["install restart_after=true"]);

    package.script().installed = Ok(());
    assert_eq!(install_at_start(&package, QuitWish::new(SHOWN)), Ok(()));
    assert_eq!(remembered.lock().unwrap().last(), Some(&None));
}

#[test]
fn a_version_waiting_from_before_shows_as_loaded_with_why_and_installs_at_the_quit() {
    let run = run(Script::default());
    run.installer.restore(&QuitWish {
        version: SHOWN.into(),
        failed: Some(InstallFailure::PasswordRefused),
        tried_at_start: false,
    });
    assert_eq!(
        run.installer.now(),
        loaded_for_quit(SHOWN, Some(InstallFailure::PasswordRefused))
    );
    assert!(run.installer.at_quit());
    assert_eq!(run.calls(), vec!["install restart_after=false"]);
}

// 6. What the window shows is what waits.
#[test]
fn a_new_look_lets_the_version_waiting_for_the_quit_go_whatever_it_finds() {
    let outcomes: [(&str, Result<Option<String>, Failure>); 3] = [
        ("offline", Err(failure(InstallFailure::Offline))),
        ("withdrawn", Ok(None)),
        ("newer", Ok(Some("0.11.2".into()))),
    ];
    for (case, found) in outcomes {
        let run = run(Script::default());
        run.installer.begin(InstallWhen::AtQuit, None);
        run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
        run.until_remembered(Some(QuitWish::new(SHOWN)), case);
        run.script.lock().unwrap().found = found;
        run.installer
            .begin(InstallWhen::AtQuit, Some("0.11.1".into()));
        run.until(case, |l| {
            matches!(
                l,
                UpdateLoad::Failed { .. } | UpdateLoad::Idle | UpdateLoad::NewerThanShown { .. }
            )
        });
        assert_eq!(run.remembered().last(), Some(&None), "{case}");
        assert!(
            !run.installer.at_quit(),
            "{case}: nothing installs at the Quit"
        );
        assert!(
            !run.calls().iter().any(|c| c.starts_with("install")),
            "{case}"
        );
    }
}

#[test]
fn install_now_takes_the_package_that_is_here_without_the_net() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    run.script.lock().unwrap().found = Err(failure(InstallFailure::Offline));
    assert_eq!(
        run.installer
            .begin(InstallWhen::AfterDictation, Some(SHOWN.into())),
        Begun::Started
    );
    run.until("restarting", |l| *l == restarting());
    run.until_calls(
        &[
            "find",
            "load 0.11.0",
            "install restart_after=true",
            "restart",
        ],
        "installed once, then the restart",
    );
}

#[test]
fn the_same_version_for_the_quit_again_changes_nothing() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert_eq!(
        run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into())),
        Begun::AlreadyUnderWay
    );
    run.stays(&loaded_for_quit(SHOWN, None));
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
}

// 12. A panic in the installer's thread doesn't leave it under way.
#[test]
fn a_panic_on_the_installers_thread_fails_and_lets_dictations_go_on() {
    let run = run(Script {
        find_panics: true,
        ends_process: true,
        ..Script::default()
    });
    run.installer.begin(InstallWhen::AfterDictation, None);
    let failed = run.until("failed", |l| matches!(l, UpdateLoad::Failed { .. }));
    assert!(matches!(
        failed,
        UpdateLoad::Failed {
            reason: InstallFailure::Other,
            ..
        }
    ));
    assert!(!run.board.starts_held());
    run.script.lock().unwrap().find_panics = false;
    assert_eq!(
        run.installer.begin(InstallWhen::AfterDictation, None),
        Begun::Started,
        "a new try begins"
    );
}

/// The Quit's own thread installs, and a log-out may wait for its end.
#[test]
fn a_panic_while_the_quit_installs_ends_the_quit_all_the_same() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, None);
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    run.until_remembered(Some(QuitWish::new(SHOWN)), "kept once loaded");
    run.script
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .while_installing = Some(Box::new(|| panic!("the updater's own")));
    let quitting = run.installer.clone();
    let quit = std::thread::spawn(move || quitting.at_quit());
    assert_eq!(quit.join().ok(), Some(false), "nothing installed, no panic");
    assert!(matches!(
        run.installer.now(),
        UpdateLoad::Failed {
            reason: InstallFailure::Other,
            ..
        }
    ));
    assert_eq!(
        run.remembered().last(),
        Some(&Some(QuitWish {
            version: SHOWN.into(),
            failed: Some(InstallFailure::Other),
            tried_at_start: false,
        })),
        "the next start says so"
    );
    assert!(!run.installer.at_quit(), "a second Quit doesn't wait");
}

// 9. The work beside dictations is waited for and held off.
#[test]
fn work_beside_dictations_is_waited_for_and_held_off() {
    let run = run(Script::default());
    let guard = run.work.begin().expect("nothing holds yet");
    run.installer.begin(InstallWhen::AfterDictation, None);
    run.until("waiting", |l| *l == waiting(false));
    run.stays(&waiting(false));
    drop(guard);
    run.until("restarting", |l| *l == restarting());
    assert!(
        run.work.begin().is_none(),
        "no new work while DanyWhere starts again"
    );
}

#[test]
fn the_gate_holds_work_off_with_starts_and_lets_both_go() {
    let board = PhaseBoard::default();
    let work = AppWork::default();
    let jobs = Arc::new(AtomicBool::new(false));
    let seen = jobs.clone();
    let gate = DictationGate::new(board.clone(), work.clone(), move || {
        seen.load(Ordering::SeqCst)
    });
    let guard = work.begin();
    assert!(!gate.idle());
    assert!(!gate.hold_if_idle());
    assert!(!work.held() && !board.starts_held());
    drop(guard);
    jobs.store(true, Ordering::SeqCst);
    assert!(!gate.hold_if_idle());
    assert!(!work.held(), "a job: nothing held");
    jobs.store(false, Ordering::SeqCst);
    board.publish(RECORDING);
    assert!(!gate.hold_if_idle());
    assert!(!work.held(), "a dictation: nothing held");
    board.publish(DictationPhase::Idle);
    assert!(gate.hold_if_idle());
    assert!(work.begin().is_none() && board.starts_held());
    gate.release();
    assert!(work.begin().is_some() && !board.starts_held());
    board.publish(RECORDING);
    gate.hold();
    assert!(
        work.held() && board.starts_held(),
        "a Quit holds whatever runs"
    );
}

// ---- 8. a newer version another way put on disk meanwhile ---------------

/// The package loaded for the Quit, its version `SHOWN`, and on disk
/// `on_disk` by the time the person quits.
fn quit_with_on_disk(on_disk: &str) -> Run {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    run.script().on_disk = Some(on_disk.into());
    run
}

impl Run {
    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[test]
fn a_quit_installs_nothing_over_a_newer_version_already_on_disk() {
    let run = quit_with_on_disk("0.12.0");
    assert!(!run.installer.at_quit(), "nothing installed");
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
    assert_eq!(
        run.remembered().last(),
        Some(&None),
        "the wish goes: the next start must not install it either"
    );
    assert_eq!(run.installer.now(), UpdateLoad::Idle);
}

#[test]
fn a_quit_installs_nothing_where_the_same_version_is_on_disk_already() {
    let run = quit_with_on_disk(SHOWN);
    assert!(!run.installer.at_quit());
    assert_eq!(run.calls(), vec!["find", "load 0.11.0"]);
}

#[test]
fn a_quit_installs_over_an_older_version_on_disk() {
    let run = quit_with_on_disk("0.10.0");
    assert!(run.installer.at_quit());
    assert_eq!(
        run.calls(),
        vec!["find", "load 0.11.0", "install restart_after=false"]
    );
}

#[test]
fn a_quit_installs_where_the_version_on_disk_isnt_known() {
    let run = run(Script::default());
    run.installer.begin(InstallWhen::AtQuit, Some(SHOWN.into()));
    run.until("loaded", |l| *l == loaded_for_quit(SHOWN, None));
    assert!(run.installer.at_quit());
}

#[test]
fn installing_after_the_dictation_leaves_a_newer_version_on_disk_alone() {
    let run = run(Script {
        on_disk: Some("0.12.0".into()),
        ..Script::default()
    });
    run.phase(RECORDING);
    run.installer
        .begin(InstallWhen::AfterDictation, Some(SHOWN.into()));
    run.until("waiting", |l| *l == waiting(false));
    run.phase(DictationPhase::Idle);
    run.until("let go", |l| *l == UpdateLoad::Idle);
    run.stays(&UpdateLoad::Idle);
    assert_eq!(
        run.calls(),
        vec!["find", "load 0.11.0"],
        "neither installed nor restarted"
    );
    assert!(!run.board.starts_held(), "dictations go on");
}

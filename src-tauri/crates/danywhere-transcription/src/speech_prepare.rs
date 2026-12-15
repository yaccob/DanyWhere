//! DanyWhere: the preparation run of the live preview's helper.
//!
//! The first time Sharplight loads the preview's model on a computer, and
//! again after an update of the helper or the system, it translates its GPU
//! kernels: about 16 s on an M1 Pro, against under a second for a later
//! load. No dictation should wait for that, so the helper's `--prepare` run
//! does it in the background ([`Background`]): not before the app has settled
//! after its start, and never while a recording runs.
//!
//! A marker in the helper's Sharplight folder ([`marker_path`]), one per
//! model the helper runs, records what was prepared: the helper's file, the
//! model's file and the system's build ([`Prepared`]). A preparation is due
//! while the marker doesn't match ([`is_due`]); until then the preview says
//! that it is not prepared and shows no words
//! (`danywhere_core::live_preview::PreviewUnavailable::NotPrepared`). The
//! worker prepares one thing at a time and goes on while anything is due,
//! so one worker serves every model the helper is used for.
//!
//! The helper's contract: `danywhere-live-host --prepare --model <file>` loads
//! the model, warms both of its paths up and ends; its last line on stdout is
//! `{"event":"prepared",…}` with exit code 0, or `{"event":"error",
//! "message":…}` and another code ([`outcome`]).

use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The markers' folder in the helper's Sharplight folder, as the local
/// model's helper names its own.
const MARKER_DIR: &str = "danywhere-prepared";

/// How often a running preparation is looked at.
const POLL: Duration = Duration::from_millis(100);

/// After this many failed runs the worker leaves the preparation alone
/// until the app starts again: a helper that can't prepare on this computer
/// should not try every time someone asks.
const FAILURES_BEFORE_GIVING_UP: u32 = 2;

/// What tells one state of a file from another without reading it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    pub len: u64,
    pub modified_ms: u64,
}

impl FileStamp {
    pub fn of(path: &Path) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        let modified_ms = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0);
        Ok(Self {
            len: meta.len(),
            modified_ms,
        })
    }
}

/// What a preparation was run for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    pub helper: FileStamp,
    pub model: FileStamp,
    /// The system's build: an update of the system empties its GPU caches.
    pub system: String,
}

impl Prepared {
    /// What a preparation run now would be for.
    pub fn now(helper: &Path, model: &Path, system: &str) -> io::Result<Self> {
        Ok(Self {
            helper: FileStamp::of(helper)?,
            model: FileStamp::of(model)?,
            system: system.to_string(),
        })
    }
}

/// The marker's file in the helper's Sharplight folder `home` for what
/// `key` names (`live-preview`: the preview's model).
pub fn marker_path(home: &Path, key: &str) -> PathBuf {
    home.join(MARKER_DIR).join(format!("{key}.json"))
}

/// Whether a preparation is due: the marker is missing, can't be read or
/// names another helper, model or system than `current`.
pub fn is_due(marker: &Path, current: &Prepared) -> bool {
    let Ok(text) = std::fs::read_to_string(marker) else {
        return true;
    };
    match serde_json::from_str::<Prepared>(&text) {
        Ok(noted) => noted != *current,
        Err(_) => true,
    }
}

/// Notes `prepared` in the marker, replacing it as a whole.
pub fn write_marker(marker: &Path, prepared: &Prepared) -> io::Result<()> {
    if let Some(folder) = marker.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Beside it first, then a rename: the marker is never half-written.
    let temp = marker.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(prepared)?)?;
    std::fs::rename(&temp, marker)
}

/// How a preparation run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    Prepared,
    /// Ended early because a recording began.
    Interrupted,
    Failed(String),
}

/// What a helper that ended by itself says: `success` is its exit code 0,
/// `stdout` everything it printed.
pub fn outcome(success: bool, stdout: &str) -> RunEnd {
    let event = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok());
    let name = event.as_ref().and_then(|event| event["event"].as_str());
    match (name, success) {
        (Some("prepared"), true) => RunEnd::Prepared,
        (Some("error"), _) => RunEnd::Failed(
            event
                .as_ref()
                .and_then(|event| event["message"].as_str())
                .unwrap_or("the helper reported an error without a message")
                .to_string(),
        ),
        (_, true) => RunEnd::Failed("the helper ended without saying that it prepared".into()),
        (_, false) => RunEnd::Failed("the helper ended with an error".into()),
    }
}

/// Runs the helper's preparation for `model` and waits for it. `interrupted`
/// is asked every [`POLL`]; when it says so, the helper is ended at once.
/// `home` becomes the helper's `SHARPLIGHT_HOME`. Without `live` the helper
/// leaves out the model's live path (`--no-live`): a model that only
/// transcribes whole recordings never uses it. DanyWhere: with it,
/// `update_ms` is the update interval its streams will have where it isn't
/// the helper's own (`--update-ms`), so that the warm-up compiles the live
/// path the streams take.
pub fn run(
    helper: &Path,
    model: &Path,
    home: Option<&Path>,
    live: bool,
    update_ms: Option<u32>,
    interrupted: &dyn Fn() -> bool,
) -> RunEnd {
    let mut command = Command::new(helper);
    command.arg("--prepare").arg("--model").arg(model);
    match (live, update_ms) {
        (false, _) => {
            command.arg("--no-live");
        }
        (true, Some(update_ms)) => {
            command.arg("--update-ms").arg(update_ms.to_string());
        }
        (true, None) => {}
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = home {
        command.env("SHARPLIGHT_HOME", home);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window beside the app (CREATE_NO_WINDOW).
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return RunEnd::Failed(format!("couldn't start {}: {error}", helper.display()))
        }
    };
    // Read beside the wait, so a helper that prints much never stalls on a
    // full pipe.
    let mut stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(stdout) = stdout.as_mut() {
            let _ = stdout.read_to_string(&mut text);
        }
        text
    });
    let end_it = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                end_it(&mut child);
                let _ = reader.join();
                return RunEnd::Failed(format!("lost the helper: {error}"));
            }
        }
        if interrupted() {
            end_it(&mut child);
            let _ = reader.join();
            return RunEnd::Interrupted;
        }
        thread::sleep(POLL);
    };
    outcome(status.success(), &reader.join().unwrap_or_default())
}

/// What the background worker acts through.
pub trait Job: Send + Sync + 'static {
    /// Whether anything wanted is due a preparation.
    fn due(&self) -> bool;
    /// Whether a recording runs: no preparation starts or goes on then.
    fn busy(&self) -> bool;
    /// One preparation run, of the first thing that is due; it ends early
    /// when `interrupted` says so, and notes what it prepared.
    fn prepare(&self, interrupted: &dyn Fn() -> bool) -> RunEnd;
}

/// Where a helper and its Sharplight folder are, and the system's build.
#[derive(Debug, Clone)]
pub struct Place {
    pub helper: PathBuf,
    /// The helper's `SHARPLIGHT_HOME`, which also holds the markers.
    pub home: PathBuf,
    pub system: String,
}

impl Place {
    /// Whether the preparation of `model` under `key` is due; `None` when
    /// the helper's or the model's file isn't there.
    pub fn due(&self, key: &str, model: &Path) -> Option<bool> {
        let current = Prepared::now(&self.helper, model, &self.system).ok()?;
        Some(is_due(&marker_path(&self.home, key), &current))
    }
}

/// One model a helper is prepared for.
pub struct Item {
    /// Names its marker ([`marker_path`]).
    pub key: String,
    /// The model's file, looked up each time: `None` while it isn't there.
    pub model: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    /// Whether any setting wants it now: nothing is prepared for a feature
    /// that is off.
    pub wanted: Box<dyn Fn() -> bool + Send + Sync>,
    /// Whether the model's live path is prepared too: the preview's model
    /// streams, a model that transcribes whole recordings doesn't.
    pub live: bool,
    /// DanyWhere: the update interval its streams have where it isn't the
    /// helper's own (`danywhere_core::recognition::own_stream_update_ms`);
    /// its live path is prepared at it.
    pub update_ms: Option<u32>,
    /// Told each time its preparation is noted: what waited for it can go
    /// on (a model that is loaded elsewhere meanwhile).
    pub on_prepared: Box<dyn Fn() + Send + Sync>,
}

/// The worker's job for one helper: each run prepares the first item that
/// is wanted, there and not prepared, and notes it in its marker.
pub struct HelperJob {
    pub place: Place,
    /// Whether a recording runs.
    pub busy: Box<dyn Fn() -> bool + Send + Sync>,
    pub items: Vec<Item>,
}

impl HelperJob {
    /// The first item to prepare, with its model's file.
    fn next(&self) -> Option<(&Item, PathBuf)> {
        self.items.iter().find_map(|item| {
            if !(item.wanted)() {
                return None;
            }
            let model = (item.model)()?;
            self.place.due(&item.key, &model)?.then_some((item, model))
        })
    }
}

impl Job for HelperJob {
    fn due(&self) -> bool {
        self.next().is_some()
    }

    fn busy(&self) -> bool {
        (self.busy)()
    }

    fn prepare(&self, interrupted: &dyn Fn() -> bool) -> RunEnd {
        let Some((item, model)) = self.next() else {
            return RunEnd::Prepared;
        };
        let place = &self.place;
        // What it is prepared for is taken before the run: a file that
        // changes meanwhile is due again.
        let current = match Prepared::now(&place.helper, &model, &place.system) {
            Ok(current) => current,
            Err(error) => return RunEnd::Failed(format!("a file is gone: {error}")),
        };
        info!(
            "Speech helper: preparing {} ({})",
            item.key,
            model.display()
        );
        let end = run(
            &place.helper,
            &model,
            Some(&place.home),
            item.live,
            item.update_ms,
            interrupted,
        );
        if end == RunEnd::Prepared {
            if let Err(error) = write_marker(&marker_path(&place.home, &item.key), &current) {
                return RunEnd::Failed(format!("couldn't note the preparation: {error}"));
            }
            (item.on_prepared)();
        }
        end
    }
}

/// The worker's waits.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// From the app's start to its first preparation.
    pub start_delay: Duration,
    /// How long a preparation waits when a recording runs or a run failed.
    pub busy_retry: Duration,
}

impl Timing {
    /// The app's, as the local model's background work has them.
    pub const APP: Timing = Timing {
        start_delay: Duration::from_secs(15),
        busy_retry: Duration::from_secs(30),
    };
}

/// The running worker. When it is nudged, it prepares what is due, one run
/// after the other; dropping it ends the worker after what it is doing.
pub struct Background {
    nudges: mpsc::Sender<()>,
    gave_up: Arc<AtomicBool>,
}

impl Background {
    pub fn start(job: Arc<dyn Job>, timing: Timing) -> Self {
        let (nudges, inbox) = mpsc::channel();
        let gave_up = Arc::new(AtomicBool::new(false));
        let noted = Arc::clone(&gave_up);
        let worker = thread::Builder::new()
            .name("live-preview-prepare".to_string())
            .spawn(move || work(job.as_ref(), timing, &inbox, &noted));
        if let Err(error) = worker {
            warn!("Live preview: couldn't start the preparation's worker: {error}");
        }
        Self { nudges, gave_up }
    }

    /// Whether the worker has given up after failed runs. What it could not
    /// prepare should then not be held back any longer: the helper prepares
    /// at its first load instead, or shows that it can't.
    pub fn gave_up(&self) -> bool {
        self.gave_up.load(Ordering::Relaxed)
    }

    /// Says that the preview is wanted and may not be prepared. Costs
    /// nothing when it is.
    pub fn nudge(&self) {
        let _ = self.nudges.send(());
    }
}

/// The worker: after a nudge it prepares what is due, one run after the
/// other, and leaves it alone after [`FAILURES_BEFORE_GIVING_UP`] failures.
fn work(job: &dyn Job, timing: Timing, inbox: &mpsc::Receiver<()>, gave_up: &AtomicBool) {
    let started = Instant::now();
    let mut failures = 0;
    while inbox.recv().is_ok() {
        // Not before the app has settled after its start.
        if let Some(rest) = timing.start_delay.checked_sub(started.elapsed()) {
            thread::sleep(rest);
        }
        loop {
            // One run answers every nudge so far.
            while inbox.try_recv().is_ok() {}
            if failures >= FAILURES_BEFORE_GIVING_UP || !job.due() {
                break;
            }
            if job.busy() {
                thread::sleep(timing.busy_retry);
                continue;
            }
            info!("Live preview: preparing a model of the helper for this computer");
            let began = Instant::now();
            match job.prepare(&|| job.busy()) {
                // On to whatever else is due.
                RunEnd::Prepared => info!(
                    "Live preview: a model is prepared after {:.1} s",
                    began.elapsed().as_secs_f64()
                ),
                RunEnd::Interrupted => {
                    info!("Live preview: a recording began; the preparation runs again afterwards");
                    thread::sleep(timing.busy_retry);
                }
                RunEnd::Failed(why) => {
                    failures += 1;
                    if failures >= FAILURES_BEFORE_GIVING_UP {
                        gave_up.store(true, Ordering::Relaxed);
                    }
                    warn!("Live preview: the preparation failed ({why}), {failures} time(s) now");
                    thread::sleep(timing.busy_retry);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;

    fn stamp(len: u64) -> FileStamp {
        FileStamp {
            len,
            modified_ms: 1_796_600_000_000,
        }
    }

    fn prepared() -> Prepared {
        Prepared {
            helper: stamp(24_758_704),
            model: stamp(751_094_240),
            system: "26A123".to_string(),
        }
    }

    #[test]
    fn without_a_marker_a_preparation_is_due() {
        let folder = tempfile::tempdir().unwrap();
        assert!(is_due(
            &marker_path(folder.path(), "live-preview"),
            &prepared()
        ));
    }

    #[test]
    fn a_written_marker_holds_until_the_helper_the_model_or_the_system_changes() {
        let folder = tempfile::tempdir().unwrap();
        let marker = marker_path(folder.path(), "live-preview");
        write_marker(&marker, &prepared()).unwrap();
        assert!(marker.is_file(), "the marker lies in its folder");
        assert!(!is_due(&marker, &prepared()));

        let mut other_helper = prepared();
        other_helper.helper = stamp(24_758_705);
        assert!(is_due(&marker, &other_helper));
        let mut other_model = prepared();
        other_model.model.modified_ms += 1;
        assert!(is_due(&marker, &other_model));
        let mut other_system = prepared();
        other_system.system = "26B45".to_string();
        assert!(is_due(&marker, &other_system));

        // A newer preparation replaces the note.
        write_marker(&marker, &other_system).unwrap();
        assert!(!is_due(&marker, &other_system));
        assert!(is_due(&marker, &prepared()));
    }

    #[test]
    fn each_model_has_a_marker_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let preview = marker_path(folder.path(), "live-preview");
        let other = marker_path(folder.path(), "recognition-parakeet-ultra");
        assert_ne!(preview, other);
        assert_eq!(preview.parent(), other.parent());
        write_marker(&preview, &prepared()).unwrap();
        assert!(!is_due(&preview, &prepared()));
        assert!(is_due(&other, &prepared()));
    }

    #[test]
    fn a_marker_that_cant_be_read_means_due() {
        let folder = tempfile::tempdir().unwrap();
        let marker = marker_path(folder.path(), "live-preview");
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(&marker, "{ not json").unwrap();
        assert!(is_due(&marker, &prepared()));
    }

    #[test]
    fn a_files_stamp_changes_with_its_content() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("model.gguf");
        std::fs::write(&file, b"one").unwrap();
        let first = FileStamp::of(&file).unwrap();
        assert_eq!(first.len, 3);
        std::fs::write(&file, b"another").unwrap();
        assert_ne!(FileStamp::of(&file).unwrap(), first);
        assert!(FileStamp::of(&folder.path().join("missing")).is_err());
    }

    #[test]
    fn the_helpers_last_line_says_how_it_ended() {
        let fine = "{\"event\":\"hello\",\"protocol\":1}\n\
                    {\"event\":\"prepared\",\"provider\":\"metal\",\"prepare_ms\":13200}\n";
        assert_eq!(outcome(true, fine), RunEnd::Prepared);
        assert_eq!(
            outcome(
                false,
                "{\"event\":\"error\",\"message\":\"no device runs the model\"}\n"
            ),
            RunEnd::Failed("no device runs the model".to_string())
        );
        // A helper that ends well without saying so did not prepare, and
        // neither did one that says so and fails.
        assert!(matches!(outcome(true, ""), RunEnd::Failed(_)));
        assert!(matches!(outcome(true, "not json\n"), RunEnd::Failed(_)));
        assert!(matches!(outcome(false, fine), RunEnd::Failed(_)));
    }

    /// A job with `due` things to prepare, whose runs end as told, one
    /// after the other, then prepared.
    struct FakeJob {
        due: AtomicU32,
        busy: AtomicBool,
        runs: AtomicU32,
        ends: Mutex<VecDeque<RunEnd>>,
        /// A run waits until it is interrupted.
        waits: AtomicBool,
    }

    impl FakeJob {
        fn new(due: u32) -> Arc<Self> {
            Arc::new(Self {
                due: AtomicU32::new(due),
                busy: AtomicBool::new(false),
                runs: AtomicU32::new(0),
                ends: Mutex::new(VecDeque::new()),
                waits: AtomicBool::new(false),
            })
        }

        fn runs(&self) -> u32 {
            self.runs.load(Ordering::SeqCst)
        }
    }

    impl Job for FakeJob {
        fn due(&self) -> bool {
            self.due.load(Ordering::SeqCst) > 0
        }

        fn busy(&self) -> bool {
            self.busy.load(Ordering::SeqCst)
        }

        fn prepare(&self, interrupted: &dyn Fn() -> bool) -> RunEnd {
            self.runs.fetch_add(1, Ordering::SeqCst);
            if self.waits.swap(false, Ordering::SeqCst) {
                let started = Instant::now();
                while !interrupted() && started.elapsed() < Duration::from_secs(5) {
                    thread::sleep(Duration::from_millis(5));
                }
                return RunEnd::Interrupted;
            }
            let end = self
                .ends
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(RunEnd::Prepared);
            if end == RunEnd::Prepared {
                self.due.fetch_sub(1, Ordering::SeqCst);
            }
            end
        }
    }

    const QUICK: Timing = Timing {
        start_delay: Duration::from_millis(30),
        busy_retry: Duration::from_millis(20),
    };

    fn wait_until(what: impl Fn() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            if what() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn settle() {
        thread::sleep(Duration::from_millis(150));
    }

    #[test]
    fn a_nudge_prepares_what_is_due_and_only_once() {
        let job = FakeJob::new(1);
        let background = Background::start(job.clone(), QUICK);
        background.nudge();
        assert!(wait_until(|| job.runs() == 1), "it prepares");
        background.nudge();
        settle();
        assert_eq!(job.runs(), 1, "what is prepared is left alone");
    }

    #[test]
    fn one_nudge_prepares_everything_that_is_due() {
        let job = FakeJob::new(2);
        let background = Background::start(job.clone(), QUICK);
        background.nudge();
        assert!(wait_until(|| job.runs() == 2), "one run after the other");
        assert!(!job.due());
        settle();
        assert_eq!(job.runs(), 2);
    }

    #[test]
    fn nothing_is_prepared_unasked() {
        let job = FakeJob::new(1);
        let _background = Background::start(job.clone(), QUICK);
        settle();
        assert_eq!(job.runs(), 0);
    }

    #[test]
    fn what_is_not_due_is_left_alone() {
        let job = FakeJob::new(0);
        let background = Background::start(job.clone(), QUICK);
        background.nudge();
        settle();
        assert_eq!(job.runs(), 0);
    }

    #[test]
    fn nothing_runs_before_the_app_has_settled() {
        let job = FakeJob::new(1);
        let timing = Timing {
            start_delay: Duration::from_millis(400),
            ..QUICK
        };
        let started = Instant::now();
        let background = Background::start(job.clone(), timing);
        background.nudge();
        thread::sleep(Duration::from_millis(150));
        assert_eq!(job.runs(), 0, "not yet");
        assert!(wait_until(|| job.runs() == 1), "it prepares afterwards");
        assert!(started.elapsed() >= Duration::from_millis(400));
    }

    #[test]
    fn it_waits_while_a_recording_runs() {
        let job = FakeJob::new(1);
        job.busy.store(true, Ordering::SeqCst);
        let background = Background::start(job.clone(), QUICK);
        background.nudge();
        settle();
        assert_eq!(job.runs(), 0, "no run beside a recording");
        job.busy.store(false, Ordering::SeqCst);
        assert!(
            wait_until(|| job.runs() == 1),
            "it runs when the recording is over"
        );
    }

    #[test]
    fn a_recording_ends_a_running_preparation_which_comes_back() {
        let job = FakeJob::new(1);
        job.waits.store(true, Ordering::SeqCst);
        let background = Background::start(job.clone(), QUICK);
        background.nudge();
        assert!(wait_until(|| job.runs() == 1), "the first run starts");
        job.busy.store(true, Ordering::SeqCst);
        settle();
        assert_eq!(job.runs(), 1, "no second run while the recording goes on");
        job.busy.store(false, Ordering::SeqCst);
        assert!(wait_until(|| job.runs() == 2), "it comes back");
        assert!(wait_until(|| !job.due()), "and prepares");
    }

    #[test]
    fn it_gives_up_after_two_failures() {
        let job = FakeJob::new(1);
        {
            let mut ends = job.ends.lock().unwrap();
            for _ in 0..5 {
                ends.push_back(RunEnd::Failed("no device".to_string()));
            }
        }
        let background = Background::start(job.clone(), QUICK);
        assert!(!background.gave_up());
        background.nudge();
        assert!(wait_until(|| job.runs() == 2), "it tries again once");
        assert!(
            wait_until(|| background.gave_up()),
            "and says that it gave up"
        );
        background.nudge();
        settle();
        assert_eq!(job.runs(), 2, "then leaves it until the app starts again");
    }

    #[cfg(unix)]
    mod with_a_process {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        /// A shell script as the helper.
        fn helper(folder: &Path, body: &str) -> PathBuf {
            let path = folder.join("danywhere-live-host");
            crate::test_program::write(&path, &format!("#!/bin/sh\n{body}\n"));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        /// A helper that notes the model of each call in `calls` (and its
        /// arguments in `calls.args`) and ends as `ends` says, and a job
        /// for it with two items: the preview's model, which streams, and
        /// another one that only transcribes whole recordings.
        struct Setup {
            _folder: tempfile::TempDir,
            job: HelperJob,
            calls: PathBuf,
            preview: PathBuf,
            other: PathBuf,
            /// A third model, which streams at an update interval of its
            /// own; not there until a test writes it.
            unified: PathBuf,
            wanted: Arc<AtomicBool>,
            /// How often an item was told that its preparation is noted.
            told: Arc<AtomicU32>,
        }

        fn setup(ends: &str) -> Setup {
            let folder = tempfile::tempdir().unwrap();
            let calls = folder.path().join("calls");
            let script = helper(
                folder.path(),
                &format!(
                    "echo \"$3\" >> '{0}'\necho \"$@\" >> '{0}.args'\n{ends}",
                    calls.display()
                ),
            );
            let preview = folder.path().join("nemotron.gguf");
            let other = folder.path().join("parakeet.gguf");
            let unified = folder.path().join("parakeet-unified.gguf");
            std::fs::write(&preview, b"preview").unwrap();
            let wanted = Arc::new(AtomicBool::new(true));
            let told = Arc::new(AtomicU32::new(0));
            let item = |key: &str,
                        model: &Path,
                        wanted: Option<Arc<AtomicBool>>,
                        live: bool,
                        update_ms: Option<u32>| {
                let model = model.to_path_buf();
                let told = told.clone();
                Item {
                    key: key.to_string(),
                    model: Box::new(move || model.is_file().then(|| model.clone())),
                    wanted: Box::new(move || {
                        wanted
                            .as_ref()
                            .is_none_or(|wanted| wanted.load(Ordering::SeqCst))
                    }),
                    live,
                    update_ms,
                    on_prepared: Box::new(move || {
                        told.fetch_add(1, Ordering::SeqCst);
                    }),
                }
            };
            let job = HelperJob {
                place: Place {
                    helper: script,
                    home: folder.path().join("home"),
                    system: "26A123".to_string(),
                },
                busy: Box::new(|| false),
                items: vec![
                    item("live-preview", &preview, Some(wanted.clone()), true, None),
                    item("recognition", &other, None, false, None),
                    item("recognition-unified", &unified, None, true, Some(1040)),
                ],
            };
            Setup {
                _folder: folder,
                job,
                calls,
                preview,
                other,
                unified,
                wanted,
                told,
            }
        }

        const PREPARES: &str = "echo '{\"event\":\"prepared\"}'";

        fn calls(setup: &Setup) -> Vec<String> {
            std::fs::read_to_string(&setup.calls)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        }

        #[test]
        fn an_item_is_due_while_it_is_wanted_its_model_is_there_and_its_marker_is_not() {
            let setup = setup(PREPARES);
            assert!(setup.job.due(), "the preview's model is there and wanted");
            setup.wanted.store(false, Ordering::SeqCst);
            assert!(
                !setup.job.due(),
                "nothing is prepared for a setting that is off"
            );
            // The other item is always wanted, but its model isn't there yet.
            std::fs::write(&setup.other, b"other").unwrap();
            assert!(setup.job.due());
        }

        #[test]
        fn each_run_prepares_the_first_due_item_and_notes_it() {
            let setup = setup(PREPARES);
            std::fs::write(&setup.other, b"other").unwrap();
            let place = &setup.job.place;
            assert_eq!(place.due("live-preview", &setup.preview), Some(true));

            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(calls(&setup), [setup.preview.display().to_string()]);
            assert_eq!(place.due("live-preview", &setup.preview), Some(false));
            assert!(setup.job.due(), "the other model is still due");

            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(calls(&setup).len(), 2);
            assert_eq!(calls(&setup)[1], setup.other.display().to_string());
            assert!(!setup.job.due(), "everything is prepared");

            // A model that changes is due again.
            std::fs::write(&setup.preview, b"a newer preview model").unwrap();
            assert_eq!(place.due("live-preview", &setup.preview), Some(true));
            assert!(setup.job.due());
        }

        #[test]
        fn a_run_that_fails_notes_nothing() {
            let setup = setup("echo '{\"event\":\"error\",\"message\":\"no device\"}'\nexit 4");
            assert_eq!(
                setup.job.prepare(&|| false),
                RunEnd::Failed("no device".to_string())
            );
            assert!(setup.job.due(), "it stays due");
            assert_eq!(setup.told.load(Ordering::SeqCst), 0, "and nobody is told");
        }

        #[test]
        fn an_item_is_told_each_time_its_preparation_is_noted() {
            let setup = setup(PREPARES);
            std::fs::write(&setup.other, b"other").unwrap();
            assert_eq!(setup.told.load(Ordering::SeqCst), 0);

            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.told.load(Ordering::SeqCst), 1);
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.told.load(Ordering::SeqCst), 2);

            // Nothing is due: nothing ran, so there is nothing to tell.
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.told.load(Ordering::SeqCst), 2);
        }

        #[test]
        fn only_a_model_that_streams_has_its_live_path_prepared() {
            let setup = setup(PREPARES);
            std::fs::write(&setup.other, b"other").unwrap();
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);

            let args = std::fs::read_to_string(setup.calls.with_extension("args")).unwrap();
            let args: Vec<&str> = args.lines().collect();
            assert_eq!(
                args,
                [
                    format!("--prepare --model {}", setup.preview.display()),
                    format!("--prepare --model {} --no-live", setup.other.display()),
                ]
            );
        }

        #[test]
        fn a_model_whose_stream_has_an_update_interval_of_its_own_is_prepared_at_it() {
            let setup = setup(PREPARES);
            std::fs::write(&setup.unified, b"unified").unwrap();
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert!(!setup.job.due(), "everything there is prepared");

            let args = std::fs::read_to_string(setup.calls.with_extension("args")).unwrap();
            let args: Vec<&str> = args.lines().collect();
            assert_eq!(
                args,
                [
                    format!("--prepare --model {}", setup.preview.display()),
                    format!(
                        "--prepare --model {} --update-ms 1040",
                        setup.unified.display()
                    ),
                ]
            );
        }

        #[test]
        fn what_cant_be_told_is_not_due() {
            let setup = setup(PREPARES);
            let place = &setup.job.place;
            assert_eq!(
                place.due("live-preview", Path::new("/nowhere/model.gguf")),
                None
            );
            let mut no_helper = place.clone();
            no_helper.helper = PathBuf::from("/nowhere/danywhere-live-host");
            assert_eq!(no_helper.due("live-preview", &setup.preview), None);
        }

        #[test]
        fn a_helper_that_prepares_is_called_with_the_model_and_its_folder() {
            let folder = tempfile::tempdir().unwrap();
            let seen = folder.path().join("seen");
            let helper = helper(
                folder.path(),
                &format!(
                    "echo \"$@|$SHARPLIGHT_HOME\" > '{}'\n\
                     echo '{{\"event\":\"prepared\",\"provider\":\"metal\"}}'",
                    seen.display()
                ),
            );
            let model = folder.path().join("model.gguf");
            let home = folder.path().join("home");
            let end = run(&helper, &model, Some(&home), true, None, &|| false);
            assert_eq!(end, RunEnd::Prepared);
            assert_eq!(
                std::fs::read_to_string(&seen).unwrap().trim(),
                format!("--prepare --model {}|{}", model.display(), home.display())
            );

            // Without the live path, for a model that doesn't stream.
            let end = run(&helper, &model, Some(&home), false, None, &|| false);
            assert_eq!(end, RunEnd::Prepared);
            assert_eq!(
                std::fs::read_to_string(&seen).unwrap().trim(),
                format!(
                    "--prepare --model {} --no-live|{}",
                    model.display(),
                    home.display()
                )
            );

            // With its live path at an update interval of its own; without
            // the live path the interval asks for nothing.
            let end = run(&helper, &model, Some(&home), true, Some(1040), &|| false);
            assert_eq!(end, RunEnd::Prepared);
            assert_eq!(
                std::fs::read_to_string(&seen).unwrap().trim(),
                format!(
                    "--prepare --model {} --update-ms 1040|{}",
                    model.display(),
                    home.display()
                )
            );
            let end = run(&helper, &model, Some(&home), false, Some(1040), &|| false);
            assert_eq!(end, RunEnd::Prepared);
            assert_eq!(
                std::fs::read_to_string(&seen).unwrap().trim(),
                format!(
                    "--prepare --model {} --no-live|{}",
                    model.display(),
                    home.display()
                )
            );
        }

        #[test]
        fn a_helper_that_fails_says_why() {
            let folder = tempfile::tempdir().unwrap();
            let helper = helper(
                folder.path(),
                "echo '{\"event\":\"error\",\"message\":\"the model is no speech model\"}'\nexit 3",
            );
            assert_eq!(
                run(
                    &helper,
                    Path::new("/nowhere/model.gguf"),
                    None,
                    true,
                    None,
                    &|| false
                ),
                RunEnd::Failed("the model is no speech model".to_string())
            );
        }

        #[test]
        fn a_helper_that_is_missing_fails() {
            let end = run(
                Path::new("/nowhere/danywhere-live-host"),
                Path::new("/nowhere/model.gguf"),
                None,
                true,
                None,
                &|| false,
            );
            assert!(matches!(end, RunEnd::Failed(_)), "{end:?}");
        }

        #[test]
        fn an_interrupted_run_ends_the_helper_at_once() {
            let folder = tempfile::tempdir().unwrap();
            let helper = helper(folder.path(), "exec sleep 30");
            let asked = AtomicU32::new(0);
            let started = Instant::now();
            let end = run(
                &helper,
                Path::new("/nowhere/model.gguf"),
                None,
                true,
                None,
                &|| asked.fetch_add(1, Ordering::SeqCst) >= 2,
            );
            assert_eq!(end, RunEnd::Interrupted);
            assert!(started.elapsed() < Duration::from_secs(5));
        }
    }
}

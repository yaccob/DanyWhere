//! DanyWhere: the preparation run of the live preview's helper.
//!
//! The first time Sharplight loads the preview's model on a computer, and
//! again after an update of the helper or the system, it translates its GPU
//! kernels: about 16 s on an M1 Pro, against under a second for a later
//! load. No dictation should wait for that, so the helper's `--prepare` run
//! does it in the background ([`Background`]): not before the app has settled
//! after its start, and never while a dictation is under way. Ending a run
//! early loses little: what it compiled by then stays.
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
//!
//! The most urgent model comes first ([`HelperJob::urgent`]): the one a
//! dictation runs on the CPU until the GPU is ready. Where the GPU has no room
//! for a model, the helper runs it on the CPU, so nothing is prepared: it is
//! tried again later ([`RunEnd::PassedOver`]).
//!
//! A model file the helper refuses (a damaged one, or one laid out for
//! another program) is noted as refused and not asked for again
//! ([`refusal`]). What a file that is none of the core's tables does to the
//! helper is its own matter: after two failed runs that file alone is left
//! ([`Kind::OwnFile`], [`own_files`]).

pub mod own_files;
pub mod refusal;

use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// The markers' folder in the helper's Sharplight folder, as the local
/// model's helper names its own.
const MARKER_DIR: &str = "danywhere-prepared";

/// How often a running preparation is looked at.
const POLL: Duration = Duration::from_millis(100);

/// After this many failed runs the worker leaves the preparation alone
/// until the app starts again: a helper that can't prepare on this computer
/// should not try every time someone asks. The same for one file of the
/// person's own, which is then left alone by itself.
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

/// How long a preparation is put off after the helper passed over the GPU for the
/// first time, the second and every later one: what fills its memory (a game,
/// another model) rarely goes within seconds, a card too small for the model
/// never grows, and each try reads the whole model.
const PUT_OFF: [Duration; 3] = [
    Duration::from_secs(600),
    Duration::from_secs(3600),
    Duration::from_secs(6 * 3600),
];

/// How a preparation run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    Prepared,
    /// The helper ran the model on the CPU because it passed over the GPU, whose
    /// memory was full, say: nothing was compiled for the GPU.
    PassedOver(String),
    /// Ended early because a dictation began.
    Interrupted,
    /// The helper ran and refused the model's file. [`Job::prepare`] answers
    /// it once the file is noted: it isn't due any more.
    Refused(String),
    /// The run failed on a file of the person's own, which says nothing of
    /// the helper: the job counts it for this file alone.
    FileFailed(String),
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
        (Some("prepared"), true) => passed_over(event.as_ref())
            .map(RunEnd::PassedOver)
            .unwrap_or(RunEnd::Prepared),
        (Some("error"), _) => {
            let message = event
                .as_ref()
                .and_then(|event| event["message"].as_str())
                .unwrap_or("the helper reported an error without a message");
            if refusal::is_refusal(message) {
                // Without the stack trace that follows the first line.
                RunEnd::Refused(message.lines().next().unwrap_or_default().to_string())
            } else {
                RunEnd::Failed(message.to_string())
            }
        }
        (_, true) => RunEnd::Failed("the helper ended without saying that it prepared".into()),
        (_, false) => RunEnd::Failed("the helper ended with an error".into()),
    }
}

/// Why the helper ran the model on the CPU although this computer has a GPU, as
/// its line `event` says (`passed_over`, one entry per provider: its name and
/// what went wrong); `None` where it ran on a GPU, and where there is none.
fn passed_over(event: Option<&serde_json::Value>) -> Option<String> {
    let event = event.filter(|event| event["provider"] == "cpu")?;
    let reasons: Vec<&str> = event["passed_over"]
        .as_array()?
        .iter()
        .filter_map(|reason| reason.as_str())
        .filter(|reason| !reason.ends_with(": no device") && !reason.ends_with(": not available"))
        .collect();
    (!reasons.is_empty()).then(|| reasons.join("; "))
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
    /// Whether a dictation is under way, its recording or its text: no
    /// preparation starts or goes on then.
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

/// How a model stands with the helper ([`Place::standing`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Its preparation is due.
    Due,
    Prepared,
    /// The helper refused its file, for this reason.
    Refused(String),
}

impl Place {
    /// How `model` stands under `key`; `None` when the helper's or the
    /// model's file isn't there.
    pub fn standing(&self, key: &str, model: &Path) -> Option<Standing> {
        let current = Prepared::now(&self.helper, model, &self.system).ok()?;
        let refused = refusal::refusal_path(&self.home, key);
        if let Some(noted) = refusal::noted_refusal(&refused, &current) {
            return Some(Standing::Refused(noted.reason));
        }
        Some(if is_due(&marker_path(&self.home, key), &current) {
            Standing::Due
        } else {
            Standing::Prepared
        })
    }

    /// Whether the preparation of `model` under `key` is due; `None` when
    /// the helper's or the model's file isn't there.
    pub fn due(&self, key: &str, model: &Path) -> Option<bool> {
        Some(self.standing(key, model)? == Standing::Due)
    }

    /// Notes that the helper refused `model`, known under `key`, for
    /// `reason`, unless the reason is one that passes ([`refusal::lasts`]);
    /// says whether it is noted.
    pub fn refuse(&self, key: &str, model: &Path, reason: &str) -> bool {
        if !refusal::lasts(reason) {
            return false;
        }
        let noted = Prepared::now(&self.helper, model, &self.system).and_then(|of| {
            refusal::write_refusal(
                &refusal::refusal_path(&self.home, key),
                &refusal::Refusal {
                    of,
                    reason: reason.to_string(),
                },
            )
        });
        if let Err(error) = &noted {
            warn!("Speech helper: couldn't note that it refuses {key}: {error}");
        }
        noted.is_ok()
    }
}

/// What a failed preparation of an [`Item`] says something of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The live preview's model: every failure is the helper's, and after
    /// two the preview goes without a preparation.
    Preview,
    /// A model of the core's tables, whose file is the catalog's: the helper
    /// may refuse it (a damaged file), any other failure is the helper's.
    CatalogFile,
    /// A file of the person's own, or another quantization: whatever fails
    /// is the file's, and no other model waits for it.
    OwnFile,
}

/// One model a helper is prepared for.
pub struct Item {
    /// Names its marker ([`marker_path`]).
    pub key: String,
    pub kind: Kind,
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
    /// Told each time a run changed how its model stands ([`Standing`]):
    /// prepared now, or refused.
    pub on_change: Box<dyn Fn() + Send + Sync>,
}

/// The worker's job for one helper: each run prepares the first item that
/// is wanted, there and not prepared, and notes it in its marker.
pub struct HelperJob {
    pub place: Place,
    /// Whether a dictation is under way, its recording or its text.
    pub busy: Box<dyn Fn() -> bool + Send + Sync>,
    pub items: Vec<Item>,
    /// The files nobody knows beforehand ([`own_files`]), looked up each
    /// time and prepared after `items`.
    pub own: Box<dyn Fn() -> Vec<Item> + Send + Sync>,
    /// The files to prepare before all others, the most urgent first: the
    /// one a dictation runs on the CPU until then, those the settings chose.
    pub urgent: Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>,
    pub tries: Arc<Tries>,
}

/// What became of the preparations since the app started.
#[derive(Default)]
pub struct Tries {
    /// How often each item failed by itself ([`FAILURES_BEFORE_GIVING_UP`]),
    /// by its key, with the state of the file it failed with: another file in
    /// its place starts anew.
    failed: Mutex<HashMap<String, (Option<FileStamp>, u32)>>,
    /// Until when each item is put off, by its key, and how often it was
    /// ([`PUT_OFF`]).
    put_off: Mutex<HashMap<String, (Instant, usize)>>,
}

impl Tries {
    /// Whether the file `model` of the item `key` failed too often by itself,
    /// as it is now: it isn't tried again before the app starts again.
    pub fn gave_up(&self, key: &str, model: &Path) -> bool {
        self.failures(key, model) >= FAILURES_BEFORE_GIVING_UP
    }

    /// How often the item `key` failed by itself with the file `model` as
    /// it is now.
    fn failures(&self, key: &str, model: &Path) -> u32 {
        match locked(&self.failed).get(key) {
            Some((of, times)) if *of == FileStamp::of(model).ok() => *times,
            _ => 0,
        }
    }

    /// Counts `times` failures of the item `key` by itself with `model`.
    fn count(&self, key: &str, model: &Path, times: u32) {
        let before = self.failures(key, model);
        locked(&self.failed).insert(key.to_string(), (FileStamp::of(model).ok(), before + times));
    }

    /// Whether the item `key` is put off now.
    pub fn is_put_off(&self, key: &str) -> bool {
        locked(&self.put_off)
            .get(key)
            .is_some_and(|(until, _)| Instant::now() < *until)
    }

    /// Puts the item `key` off as of `now`, longer each time, and says for how
    /// long.
    pub fn put_off(&self, key: &str, now: Instant) -> Duration {
        let mut put_off = locked(&self.put_off);
        let times = put_off.get(key).map_or(0, |(_, times)| *times);
        let wait = PUT_OFF[times.min(PUT_OFF.len() - 1)];
        put_off.insert(key.to_string(), (now + wait, times + 1));
        wait
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl HelperJob {
    /// The item to prepare next, with its model's file, handed to `with`: the
    /// most urgent one that is due, else the first in order.
    fn next<R>(&self, with: impl FnOnce(&Item, PathBuf) -> R) -> Option<R> {
        let own = (self.own)();
        let urgent = (self.urgent)();
        let (item, model) = self
            .items
            .iter()
            .chain(&own)
            .filter_map(|item| Some((item, self.due_model(item)?)))
            .min_by_key(|(_, model)| {
                urgent
                    .iter()
                    .position(|file| file == model)
                    .unwrap_or(urgent.len())
            })?;
        Some(with(item, model))
    }

    /// The model's file of `item` while its preparation is wanted and due.
    fn due_model(&self, item: &Item) -> Option<PathBuf> {
        if !(item.wanted)() {
            return None;
        }
        let model = (item.model)()?;
        if self.tries.gave_up(&item.key, &model) || self.tries.is_put_off(&item.key) {
            return None;
        }
        self.place.due(&item.key, &model)?.then_some(model)
    }
}

impl Job for HelperJob {
    fn due(&self) -> bool {
        self.next(|_, _| ()).is_some()
    }

    fn busy(&self) -> bool {
        (self.busy)()
    }

    fn prepare(&self, interrupted: &dyn Fn() -> bool) -> RunEnd {
        self.next(|item, model| self.prepare_item(item, &model, interrupted))
            .unwrap_or(RunEnd::Prepared)
    }
}

impl HelperJob {
    /// One run for `item`, whose model's file is `model`, with what it
    /// leaves: the marker, or what is remembered of a file that failed.
    fn prepare_item(&self, item: &Item, model: &Path, interrupted: &dyn Fn() -> bool) -> RunEnd {
        let place = &self.place;
        // What it is prepared for is taken before the run: a file that
        // changes meanwhile is due again.
        let current = match Prepared::now(&place.helper, model, &place.system) {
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
            model,
            Some(&place.home),
            item.live,
            item.update_ms,
            interrupted,
        );
        match (end, item.kind) {
            (RunEnd::Prepared, _) => {
                if let Err(error) = write_marker(&marker_path(&place.home, &item.key), &current) {
                    return RunEnd::Failed(format!("couldn't note the preparation: {error}"));
                }
                (item.on_change)();
                RunEnd::Prepared
            }
            (RunEnd::PassedOver(why), _) => {
                self.tries.put_off(&item.key, Instant::now());
                RunEnd::PassedOver(why)
            }
            (RunEnd::Refused(reason), Kind::Preview) => RunEnd::Failed(reason),
            (RunEnd::Refused(reason), _) => {
                // Noted or not, it isn't asked for again before the app
                // starts again.
                place.refuse(&item.key, model, &reason);
                self.tries
                    .count(&item.key, model, FAILURES_BEFORE_GIVING_UP);
                (item.on_change)();
                RunEnd::Refused(reason)
            }
            (RunEnd::Failed(why), Kind::OwnFile) => {
                self.tries.count(&item.key, model, 1);
                RunEnd::FileFailed(why)
            }
            (end, _) => end,
        }
    }
}

/// The worker's waits.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// From the app's start to its first preparation.
    pub start_delay: Duration,
    /// How long a preparation waits when a dictation is under way. Short, since
    /// the CPU runs the model until the preparation is done.
    pub busy_retry: Duration,
    /// How long it waits after a run that failed.
    pub failed_retry: Duration,
}

impl Timing {
    /// The app's, as the local model's background work has them.
    pub const APP: Timing = Timing {
        start_delay: Duration::from_secs(15),
        busy_retry: Duration::from_secs(5),
        failed_retry: Duration::from_secs(30),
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
                    info!("Live preview: a dictation began; the preparation runs again afterwards");
                    thread::sleep(timing.busy_retry);
                }
                RunEnd::PassedOver(why) => info!(
                    "Speech helper: the GPU had no room to prepare this model; the CPU runs it \
                     for now ({why})"
                ),
                RunEnd::Refused(why) => {
                    warn!("Speech helper: it refuses this model's file ({why})")
                }
                RunEnd::FileFailed(why) => {
                    warn!("Speech helper: the preparation of this model's file failed ({why})");
                    thread::sleep(timing.failed_retry);
                }
                RunEnd::Failed(why) => {
                    failures += 1;
                    if failures >= FAILURES_BEFORE_GIVING_UP {
                        gave_up.store(true, Ordering::Relaxed);
                    }
                    warn!("Live preview: the preparation failed ({why}), {failures} time(s) now");
                    thread::sleep(timing.failed_retry);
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
        // One that ran the model on the CPU because the GPU was full compiled
        // nothing for it; on a computer without a GPU there is nothing more to
        // prepare.
        let on_the_cpu = |passed_over: &str| {
            format!(
                "{{\"event\":\"prepared\",\"provider\":\"cpu\",\"passed_over\":[{passed_over}]}}\n"
            )
        };
        assert_eq!(
            outcome(
                true,
                &on_the_cpu("\"vulkan: VulkanException: ErrorOutOfDeviceMemory\"")
            ),
            RunEnd::PassedOver("vulkan: VulkanException: ErrorOutOfDeviceMemory".to_string())
        );
        for no_gpu in ["", "\"vulkan: no device\"", "\"vulkan: not available\""] {
            assert_eq!(outcome(true, &on_the_cpu(no_gpu)), RunEnd::Prepared);
        }
        let on_the_gpu = "{\"event\":\"prepared\",\"provider\":\"vulkan\",\"passed_over\":[]}\n";
        assert_eq!(outcome(true, on_the_gpu), RunEnd::Prepared);
        // A helper that ends well without saying so did not prepare, and
        // neither did one that says so and fails.
        assert!(matches!(outcome(true, ""), RunEnd::Failed(_)));
        // What the helper says of a file that ends in the middle (measured
        // on macrental-m6), and what is kept of it.
        let refused = "{\"event\":\"error\",\"message\":\"System.InvalidOperationException: no provider loads the model (metal: InvalidDataException: Tensor 'enc.blocks.13.ff2.linear1.weight' extends beyond the end of the file (offset 69147936, size 589824, file 69611920).; cpu: the same)\\n   at DanyWhere.LiveHost.Program.<LoadAsync>d__13.MoveNext()\"}\n";
        let RunEnd::Refused(reason) = outcome(false, refused) else {
            panic!("the helper refused the file");
        };
        assert!(reason.contains("extends beyond the end of the file"));
        assert_eq!(reason.lines().count(), 1, "{reason}");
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
                while !interrupted() && started.elapsed() < Duration::from_secs(30) {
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
        failed_retry: Duration::from_millis(20),
    };

    fn wait_until(what: impl Fn() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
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
            danywhere_core::test_program::write(&path, &format!("#!/bin/sh\n{body}\n"));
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
                    kind: if key == "live-preview" {
                        Kind::Preview
                    } else {
                        Kind::CatalogFile
                    },
                    model: Box::new(move || model.is_file().then(|| model.clone())),
                    wanted: Box::new(move || {
                        wanted
                            .as_ref()
                            .is_none_or(|wanted| wanted.load(Ordering::SeqCst))
                    }),
                    live,
                    update_ms,
                    on_change: Box::new(move || {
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
                own: Box::new(Vec::new),
                urgent: Box::new(Vec::new),
                tries: Arc::default(),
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

        /// What the helper says of a file no device loads.
        const REFUSES: &str = "echo '{\"event\":\"error\",\"message\":\"System.InvalidOperationException: no provider loads the model (metal: InvalidDataException: a; cpu: InvalidDataException: a)\"}'\nexit 1";

        /// The helper refuses the file named `bad.gguf` and crashes on one
        /// named `crash.gguf`; it prepares every other.
        fn refuses_bad_and_crashes_on_crash() -> String {
            format!(
                "case \"$3\" in */bad.gguf) {} ;; */crash.gguf) exit 134 ;; esac\n{PREPARES}",
                REFUSES.replace('\n', "; ")
            )
        }

        /// `setup`'s job with the files `names` of the person's own, all
        /// there, and nothing else.
        fn with_own_files(setup: &mut Setup, names: &[&str]) -> Vec<PathBuf> {
            let folder = setup.preview.parent().unwrap().to_path_buf();
            let files: Vec<PathBuf> = names.iter().map(|name| folder.join(name)).collect();
            for file in &files {
                std::fs::write(file, b"a model of the person's own").unwrap();
            }
            let (own, told) = (files.clone(), setup.told.clone());
            setup.job.items.clear();
            setup.job.own = Box::new(move || {
                own.iter()
                    .map(|file| {
                        let (model, told) = (file.clone(), told.clone());
                        Item {
                            key: own_files::file_key(file),
                            kind: Kind::OwnFile,
                            model: Box::new(move || model.is_file().then(|| model.clone())),
                            wanted: Box::new(|| true),
                            live: false,
                            update_ms: None,
                            on_change: Box::new(move || {
                                told.fetch_add(1, Ordering::SeqCst);
                            }),
                        }
                    })
                    .collect()
            });
            files
        }

        #[test]
        fn the_persons_own_files_are_prepared_after_the_items() {
            let mut setup = setup(PREPARES);
            let items = std::mem::take(&mut setup.job.items);
            let files = with_own_files(&mut setup, &["mine.gguf"]);
            setup.job.items = items;

            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert_eq!(
                calls(&setup),
                [
                    setup.preview.display().to_string(),
                    files[0].display().to_string()
                ]
            );
            assert!(!setup.job.due(), "everything is prepared");
            assert_eq!(setup.told.load(Ordering::SeqCst), 2);
        }

        /// A dictation with a model the helper isn't prepared for runs on the
        /// CPU until then, so that model comes before all others.
        #[test]
        fn the_urgent_files_are_prepared_before_all_others() {
            let mut setup = setup(PREPARES);
            std::fs::write(&setup.other, b"other").unwrap();
            std::fs::write(&setup.unified, b"unified").unwrap();
            let items = std::mem::take(&mut setup.job.items);
            let files = with_own_files(&mut setup, &["first.gguf", "mine.gguf"]);
            setup.job.items = items;
            let urgent = vec![
                files[1].clone(),
                PathBuf::from("/nowhere/deleted.gguf"),
                setup.unified.clone(),
            ];
            setup.job.urgent = Box::new(move || urgent.clone());

            while setup.job.due() {
                assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            }
            let in_this_order: Vec<String> = [
                &files[1],
                &setup.unified,
                &setup.preview,
                &setup.other,
                &files[0],
            ]
            .iter()
            .map(|file| file.display().to_string())
            .collect();
            assert_eq!(calls(&setup), in_this_order);
        }

        #[test]
        fn a_model_the_gpu_had_no_room_for_stays_due_and_is_put_off() {
            let mut setup = setup(
                "echo '{\"event\":\"prepared\",\"provider\":\"cpu\",\"passed_over\":[\"metal: full\"]}'",
            );
            let file = with_own_files(&mut setup, &["mine.gguf"]).remove(0);
            let key = own_files::file_key(&file);

            assert_eq!(
                setup.job.prepare(&|| false),
                RunEnd::PassedOver("metal: full".to_string())
            );
            assert_eq!(setup.told.load(Ordering::SeqCst), 0, "it isn't prepared");
            assert_eq!(setup.job.place.due(&key, &file), Some(true));
            assert!(!setup.job.due(), "but not tried again at once");
            assert!(!setup.job.tries.gave_up(&key, &file));

            // Only after a while, and after a longer one each time.
            let long_ago = Instant::now() - Duration::from_secs(1);
            let passed = |tries: &Tries| {
                let wait = tries.put_off(&key, long_ago);
                locked(&tries.put_off).get_mut(&key).unwrap().0 = long_ago;
                wait
            };
            assert_eq!(passed(&setup.job.tries), PUT_OFF[1]);
            assert!(setup.job.due());
            assert_eq!(passed(&setup.job.tries), PUT_OFF[2]);
            assert_eq!(passed(&setup.job.tries), PUT_OFF[2]);
        }

        #[test]
        fn a_file_the_helper_refuses_is_noted_and_not_asked_for_again() {
            let mut setup = setup(&refuses_bad_and_crashes_on_crash());
            let files = with_own_files(&mut setup, &["bad.gguf"]);
            let key = own_files::file_key(&files[0]);

            let end = setup.job.prepare(&|| false);
            assert!(matches!(end, RunEnd::Refused(_)), "{end:?}");
            assert!(!setup.job.due(), "it isn't asked for again");
            assert!(matches!(
                setup.job.place.standing(&key, &files[0]),
                Some(Standing::Refused(reason)) if reason.contains("no provider loads")
            ));
            assert_eq!(setup.told.load(Ordering::SeqCst), 1, "the page can say so");
            // The note outlives the app.
            setup.job.tries = Arc::default();
            assert!(!setup.job.due());

            // A better file in its place is asked for.
            std::fs::write(&files[0], b"the same model, whole this time").unwrap();
            assert_eq!(
                setup.job.place.standing(&key, &files[0]),
                Some(Standing::Due)
            );
            assert!(setup.job.due());
        }

        #[test]
        fn a_refusal_that_passes_is_not_noted_but_waits_for_the_next_start() {
            let mut setup = setup(
                "echo '{\"event\":\"error\",\"message\":\"no provider loads the model (metal: OutOfMemoryException: x; cpu: OutOfMemoryException: x)\"}'\nexit 1",
            );
            let files = with_own_files(&mut setup, &["large.gguf"]);
            assert!(matches!(setup.job.prepare(&|| false), RunEnd::Refused(_)));
            assert!(!setup.job.due(), "not again before the next start");
            assert_eq!(
                setup
                    .job
                    .place
                    .standing(&own_files::file_key(&files[0]), &files[0]),
                Some(Standing::Due),
                "nothing is held against the file"
            );
            setup.job.tries = Arc::default();
            assert!(setup.job.due());
        }

        #[test]
        fn a_catalogs_file_the_helper_refuses_is_noted_too_and_the_previews_is_a_failure() {
            let mut setup = setup(REFUSES);
            std::fs::write(&setup.other, b"other").unwrap();
            // The preview's model first: as before, its failure is the
            // helper's, and after two the preview goes without a
            // preparation.
            let end = setup.job.prepare(&|| false);
            assert!(matches!(end, RunEnd::Failed(_)), "{end:?}");
            assert!(setup.job.due());

            setup.job.items.remove(0);
            let end = setup.job.prepare(&|| false);
            assert!(matches!(end, RunEnd::Refused(_)), "{end:?}");
            assert!(matches!(
                setup.job.place.standing("recognition", &setup.other),
                Some(Standing::Refused(_))
            ));
            assert!(!setup.job.due());
        }

        #[test]
        fn a_file_that_fails_holds_no_other_file_up() {
            let mut setup = setup(&refuses_bad_and_crashes_on_crash());
            let files = with_own_files(
                &mut setup,
                &["bad.gguf", "crash.gguf", "good.gguf", "fine.gguf"],
            );
            let place = setup.job.place.clone();
            let seen = setup.calls.clone();
            let background = Background::start(Arc::new(setup.job), QUICK);
            background.nudge();

            let standing = |file: &PathBuf| place.standing(&own_files::file_key(file), file);
            assert!(
                wait_until(|| standing(&files[2]) == Some(Standing::Prepared)
                    && standing(&files[3]) == Some(Standing::Prepared)),
                "the files that work are prepared"
            );
            assert!(matches!(standing(&files[0]), Some(Standing::Refused(_))));
            assert_eq!(standing(&files[1]), Some(Standing::Due));
            assert!(!background.gave_up(), "the helper itself is fine");
            background.nudge();
            settle();
            let seen = std::fs::read_to_string(seen).unwrap();
            let times = |file: &PathBuf| {
                seen.lines()
                    .filter(|line| Path::new(line) == file.as_path())
                    .count()
            };
            assert_eq!(
                files.iter().map(times).collect::<Vec<_>>(),
                [1, 2, 1, 1],
                "the one that crashes the helper is tried twice, the others once"
            );
        }

        #[test]
        fn a_preparation_that_works_ends_the_note_of_a_refusal() {
            // A dictation's load was refused although the helper had been
            // prepared for the file: the note wins over the marker.
            let mut setup = setup(PREPARES);
            let files = with_own_files(&mut setup, &["mine.gguf"]);
            let (key, place) = (own_files::file_key(&files[0]), setup.job.place.clone());
            assert_eq!(setup.job.prepare(&|| false), RunEnd::Prepared);
            assert!(place.refuse(&key, &files[0], "the file changed its mind"));
            assert!(matches!(
                place.standing(&key, &files[0]),
                Some(Standing::Refused(_))
            ));
            // Another helper starts anew.
            std::fs::write(&place.helper, b"a newer helper").unwrap();
            assert_eq!(place.standing(&key, &files[0]), Some(Standing::Due));
        }

        #[test]
        fn an_item_is_told_each_time_its_model_is_prepared() {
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
            let helper = helper(folder.path(), "exec sleep 60");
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
            assert!(started.elapsed() < Duration::from_secs(30));
        }
    }
}

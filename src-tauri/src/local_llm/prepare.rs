//! DanyWhere: the preparation run of the local model (user, 2026-12-01:
//! option A of the sidecar report
//! `qa/out/2026-12-01_0914_sharplight-einbinden/berichte/slm.md`, question 6
//! of `qa/2026-12-01_0914_sharplight-einbinden.md`).
//!
//! The first load of a model in Sharplight translates its GPU kernels: 25 to
//! 30 s on an M1 Pro, against 3 to 4 s for a later load. The helper's
//! `--prepare` run loads the model as the server would and ends, without a
//! port; that fills Sharplight's storage and the system's GPU caches, so no
//! post-processing waits for the translation. It runs in the background
//! (`super::prewarm`) and never next to a server
//! (`super::server::LocalServer::prepare`).
//!
//! A marker in Sharplight's storage ([`marker_path`]) records what was last
//! prepared: the helper, the system's build, the model's file and the load
//! options ([`Prepared`]). A preparation is due when the marker doesn't match
//! ([`is_due`]): after the download, after an update of DanyWhere, the helper
//! or the system. The helper's executable is .NET's apphost, the same bytes
//! in every build, so its identity includes the assemblies next to it
//! ([`helper_parts`]).
//!
//! The helper's contract: `danywhere-llm-host --prepare` with the server's
//! model and load options ([`arguments`]) and its variables; progress lines
//! `prepare: …` on stderr and one JSON line on stdout at the end
//! ([`parse_outcome`]); exit 0 ok, 2 arguments, 3 the model's file, 4 doesn't
//! fit or no device, 1 anything else (a SIGTERM too). It ends soon after
//! SIGTERM, and at once when its standard input closes, so it never outlives
//! DanyWhere; DanyWhere ends it hard [`GRACE`] after the SIGTERM ([`run`]).

use super::engine::SHARPLIGHT_HOST;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// How long a preparation may take to end after it was asked to.
pub const GRACE: Duration = Duration::from_secs(10);

/// How often a running preparation is looked at.
const POLL: Duration = Duration::from_millis(100);

/// The folder of the markers in Sharplight's storage.
const MARKER_DIR: &str = "danywhere-prepared";

/// The files next to the helper's executable that change with its build
/// (the executable, .NET's apphost, doesn't): the helper's own assembly,
/// named after the executable (`AssemblyName` danywhere-llm-host), and
/// Sharplight's. An AOT build has neither.
pub fn helper_parts(helper: &Path) -> Vec<PathBuf> {
    let Some(folder) = helper.parent() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    if let Some(stem) = helper.file_stem() {
        let mut own = stem.to_os_string();
        own.push(".dll");
        parts.push(folder.join(own));
    }
    parts.push(folder.join("Sharplight.Core.dll"));
    parts
}

/// The helper's arguments for preparing `model`: the server's model and
/// load options (`server::load_options`), no port and no key, and it ends
/// when its standard input closes.
pub fn arguments(model: &Path) -> Vec<String> {
    let mut args = vec![
        "--prepare".to_string(),
        "--model".to_string(),
        model.to_string_lossy().into_owned(),
    ];
    args.extend(super::server::load_options());
    args.push("--exit-on-stdin-eof".to_string());
    args
}

/// A file as the marker records it: where, how large, when last changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    pub path: PathBuf,
    pub size: u64,
    /// The last change, in nanoseconds since 1970 (0 when unknown).
    pub modified_ns: u64,
}

impl FileStamp {
    /// The stamp of `path` as it is now.
    pub fn of(path: &Path) -> io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_nanos() as u64)
            .unwrap_or(0);
        Ok(Self {
            path: path.to_path_buf(),
            size: metadata.len(),
            modified_ns,
        })
    }
}

/// What a preparation was for: what the marker compares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    /// The helper: its executable, then those of [`helper_parts`] next to
    /// it.
    pub helper: Vec<FileStamp>,
    /// The system's version down to its build ([`os_build`]).
    pub os_build: String,
    /// The model's file.
    pub model: FileStamp,
    /// The load options (`server::load_options`).
    pub options: Vec<String>,
}

impl Prepared {
    /// What preparing `model` with `helper` on `os_build` with `options`
    /// would be now.
    pub fn now(
        helper: &Path,
        model: &Path,
        os_build: &str,
        options: Vec<String>,
    ) -> io::Result<Self> {
        let mut stamps = vec![FileStamp::of(helper)?];
        for path in helper_parts(helper) {
            if path.is_file() {
                stamps.push(FileStamp::of(&path)?);
            }
        }
        Ok(Self {
            helper: stamps,
            os_build: os_build.to_string(),
            model: FileStamp::of(model)?,
            options,
        })
    }
}

/// The marker's file: what was prepared, and for the reader the Sharplight
/// version the helper reported.
#[derive(Debug, Serialize, Deserialize)]
struct Marker {
    #[serde(flatten)]
    prepared: Prepared,
    #[serde(default)]
    sharplight: String,
}

/// The marker of `model`'s preparation in Sharplight's storage
/// `sharplight_home`: one per model file.
pub fn marker_path(sharplight_home: &Path, model: &Path) -> PathBuf {
    let name = model
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "model".to_string());
    sharplight_home
        .join(MARKER_DIR)
        .join(format!("{name}.json"))
}

/// Whether a preparation is due: the marker at `marker` is missing,
/// unreadable or records something else than `current`.
pub fn is_due(marker: &Path, current: &Prepared) -> bool {
    let recorded = std::fs::read(marker)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Marker>(&bytes).ok());
    recorded.as_ref().map(|marker| &marker.prepared) != Some(current)
}

/// Writes `prepared` as the marker at `marker`, whole or not at all, with
/// the `sharplight` version the helper reported.
pub fn write_marker(marker: &Path, prepared: &Prepared, sharplight: &str) -> io::Result<()> {
    if let Some(folder) = marker.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let content = serde_json::to_vec_pretty(&Marker {
        prepared: prepared.clone(),
        sharplight: sharplight.to_string(),
    })
    .map_err(io::Error::other)?;
    let partial = marker.with_extension("json.partial");
    std::fs::write(&partial, content)?;
    std::fs::rename(&partial, marker)
}

/// How the helper's run ended: its exit code (`None` after a signal) and
/// what it wrote on stdout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub code: Option<i32>,
    pub stdout: String,
}

/// What a preparation that ended came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Loaded and ended: Sharplight's caches are filled.
    Prepared {
        seconds: f64,
        provider: String,
        device: String,
        sharplight: String,
    },
    /// It failed: `error` as the contract names it (`usage`,
    /// `model_unreadable`, `does_not_fit`, `load_failed`) or, without a
    /// result line, after the exit code.
    Failed { error: String, message: String },
}

/// The outcome of a run that `ended`: its last JSON line on stdout, which
/// counts only with exit code 0 when it says `ok`.
pub fn parse_outcome(ended: &Ended) -> Outcome {
    let result = ended
        .stdout
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| line.starts_with('{'))
        .find_map(|line| serde_json::from_str::<Value>(line).ok());
    let text = |json: &Value, key: &str| {
        json.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    match result {
        Some(json) if json.get("ok") == Some(&Value::Bool(true)) => {
            if ended.code == Some(0) {
                Outcome::Prepared {
                    seconds: json.get("seconds").and_then(Value::as_f64).unwrap_or(0.0),
                    provider: text(&json, "provider"),
                    device: text(&json, "device"),
                    sharplight: text(&json, "sharplight"),
                }
            } else {
                Outcome::Failed {
                    error: error_of_exit(ended.code).to_string(),
                    message: format!("it said ok but exited with {:?}", ended.code),
                }
            }
        }
        Some(json) if json.get("ok") == Some(&Value::Bool(false)) => {
            let error = text(&json, "error");
            Outcome::Failed {
                error: if error.is_empty() {
                    error_of_exit(ended.code).to_string()
                } else {
                    error
                },
                message: text(&json, "message"),
            }
        }
        // A result line that parsed but says neither ok nor not ok.
        Some(json) => {
            let shown = beginning(&json.to_string());
            unreadable(&shown)
        }
        None if ended.stdout.trim().is_empty() => Outcome::Failed {
            error: error_of_exit(ended.code).to_string(),
            message: "no result line".to_string(),
        },
        None => unreadable(&beginning(&ended.stdout)),
    }
}

/// How many characters of an unreadable result an error and the log show.
const UNREADABLE_SHOWN: usize = 80;

/// The beginning of `text`, on one line and cut short.
fn beginning(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(UNREADABLE_SHOWN)
        .collect();
    if text.chars().count() > UNREADABLE_SHOWN {
        format!("{line}…")
    } else {
        line
    }
}

/// A run whose output holds no result line that can be read.
fn unreadable(shown: &str) -> Outcome {
    Outcome::Failed {
        error: "unreadable".to_string(),
        message: format!("unreadable result, it began: {shown}"),
    }
}

/// The contract's error for an exit code, for a run without a result line.
fn error_of_exit(code: Option<i32>) -> &'static str {
    match code {
        Some(0) => "no_result",
        Some(2) => "usage",
        Some(3) => "model_unreadable",
        Some(4) => "does_not_fit",
        Some(_) => "failed",
        None => "ended_by_signal",
    }
}

/// How to start one preparation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareSpec {
    pub binary: PathBuf,
    pub model: PathBuf,
}

/// A running preparation.
pub trait Preparation: Send {
    /// `Some` once it has ended.
    fn poll(&mut self) -> Option<Ended>;
    /// Asks it to end (SIGTERM).
    fn terminate(&mut self);
    /// Ends it at once and waits for it.
    fn kill(&mut self);
}

/// Starts preparations; tests start a stand-in.
pub trait Preparer: Send + Sync {
    fn start(&self, spec: &PrepareSpec) -> io::Result<Box<dyn Preparation>>;
}

/// How [`run`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEnd {
    /// It ended by itself.
    Ended(Ended),
    /// It was asked to end; `forced` when it didn't within the grace time.
    Cancelled { forced: bool },
}

/// Waits for `process` to end. Once `cancel` turns true (or its sender is
/// gone), asks it to end and, after `grace`, ends it hard.
pub async fn run(
    mut process: Box<dyn Preparation>,
    mut cancel: tokio::sync::watch::Receiver<bool>,
    grace: Duration,
) -> RunEnd {
    loop {
        if let Some(ended) = process.poll() {
            return RunEnd::Ended(ended);
        }
        if *cancel.borrow_and_update() {
            break;
        }
        // Woken by the ask or after a poll's time; a sender that is gone
        // asks too.
        if let Ok(Err(_)) = tokio::time::timeout(POLL, cancel.changed()).await {
            break;
        }
    }
    process.terminate();
    let asked = std::time::Instant::now();
    while asked.elapsed() < grace {
        if process.poll().is_some() {
            return RunEnd::Cancelled { forced: false };
        }
        tokio::time::sleep(POLL).await;
    }
    process.kill();
    RunEnd::Cancelled { forced: true }
}

/// Starts the real helper: its progress into
/// `<log_dir>/danywhere-llm-host-prepare.log`, its result line into
/// `<log_dir>/danywhere-llm-host-prepare.out` (the last run only).
pub struct ProcessPreparer {
    pub log_dir: PathBuf,
    /// Sharplight's own storage (`server::SHARPLIGHT_HOME_VAR`).
    pub sharplight_home: PathBuf,
}

impl ProcessPreparer {
    /// The run's progress lines.
    pub fn log_file(&self) -> PathBuf {
        self.log_dir.join(format!("{SHARPLIGHT_HOST}-prepare.log"))
    }

    /// The run's result line.
    fn result_file(&self) -> PathBuf {
        self.log_dir.join(format!("{SHARPLIGHT_HOST}-prepare.out"))
    }
}

impl Preparer for ProcessPreparer {
    fn start(&self, spec: &PrepareSpec) -> io::Result<Box<dyn Preparation>> {
        std::fs::create_dir_all(&self.log_dir)?;
        let result = self.result_file();
        let mut command = std::process::Command::new(&spec.binary);
        command
            .args(arguments(&spec.model))
            // It ends when this input closes: with DanyWhere at the latest.
            .stdin(std::process::Stdio::piped())
            .stdout(std::fs::File::create(&result)?)
            .stderr(std::fs::File::create(self.log_file())?);
        super::server::apply_environment(&mut command, &self.sharplight_home)?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for a helper of a windowed app.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn()?;
        Ok(Box::new(ChildPreparation { child, result }))
    }
}

/// The real helper's run.
struct ChildPreparation {
    child: std::process::Child,
    /// Where its stdout goes.
    result: PathBuf,
}

impl Preparation for ChildPreparation {
    fn poll(&mut self) -> Option<Ended> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => Some(Ended {
                code: status.code(),
                stdout: std::fs::read_to_string(&self.result).unwrap_or_default(),
            }),
            Err(error) => {
                log::warn!("Can't wait for the local model's preparation: {error}");
                Some(Ended {
                    code: None,
                    stdout: String::new(),
                })
            }
        }
    }

    fn terminate(&mut self) {
        terminate(&mut self.child);
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ChildPreparation {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.kill();
        }
    }
}

/// Asks `child` to end: SIGTERM, which the helper answers by ending soon.
#[cfg(unix)]
fn terminate(child: &mut std::process::Child) {
    // SAFETY: kill(2) with the id of our own child, which hasn't been
    // waited for; it only sends a signal.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
}

/// Asks `child` to end: Windows has no SIGTERM, so it ends at once.
#[cfg(not(unix))]
fn terminate(child: &mut std::process::Child) {
    let _ = child.kill();
}

/// The system's version down to its build, as the marker records it: on a
/// Mac the version and build (`kern.osproductversion`, `kern.osversion`).
#[cfg(target_os = "macos")]
pub fn os_build() -> String {
    format!(
        "macos {} {}",
        sysctl_text(c"kern.osproductversion"),
        sysctl_text(c"kern.osversion")
    )
}

/// A text value of `sysctl`, or "" when it can't be read.
#[cfg(target_os = "macos")]
fn sysctl_text(name: &std::ffi::CStr) -> String {
    let mut buffer = [0u8; 256];
    let mut len = buffer.len();
    // SAFETY: `buffer` and `len` are valid for writes of `len` bytes; no new
    // value is passed.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return String::new();
    }
    String::from_utf8_lossy(&buffer[..len.min(buffer.len())])
        .trim_end_matches('\0')
        .trim()
        .to_string()
}

/// The system's version down to its build, as the marker records it: on
/// Linux the distribution's version and the kernel's release.
#[cfg(target_os = "linux")]
pub fn os_build() -> String {
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    format!("linux {} {}", tauri_plugin_os::version(), kernel.trim())
}

/// The system's version down to its build, as the marker records it: on
/// Windows its version with the build number.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn os_build() -> String {
    format!("{} {}", std::env::consts::OS, tauri_plugin_os::version())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// How a stand-in preparation behaves.
    #[derive(Clone)]
    pub(crate) enum Behaviour {
        /// It ends by itself after this many polls, with this result.
        EndsAfter(usize, Ended),
        /// It runs until it is asked to end, then ends.
        RunsUntilAsked,
        /// It runs until it is ended hard.
        IgnoresTheAsk,
    }

    /// What the stand-ins did, shared with the test.
    #[derive(Clone, Default)]
    pub(crate) struct Record {
        pub(crate) starts: Arc<AtomicUsize>,
        pub(crate) terminates: Arc<AtomicUsize>,
        pub(crate) kills: Arc<AtomicUsize>,
        pub(crate) alive: Arc<AtomicBool>,
        /// Shared with a `FakeLauncher` to see the order of things.
        pub(crate) events: Arc<Mutex<Vec<String>>>,
    }

    pub(crate) struct FakePreparation {
        behaviour: Behaviour,
        polls: usize,
        asked: bool,
        record: Record,
    }

    impl FakePreparation {
        fn end(&mut self) {
            if self.record.alive.swap(false, Ordering::SeqCst) {
                self.record
                    .events
                    .lock()
                    .unwrap()
                    .push("preparation ended".to_string());
            }
        }
    }

    impl Preparation for FakePreparation {
        fn poll(&mut self) -> Option<Ended> {
            self.polls += 1;
            if !self.record.alive.load(Ordering::SeqCst) {
                return Some(Ended {
                    code: None,
                    stdout: String::new(),
                });
            }
            match &self.behaviour {
                Behaviour::EndsAfter(polls, ended) if self.polls > *polls => {
                    let ended = ended.clone();
                    self.end();
                    Some(ended)
                }
                Behaviour::RunsUntilAsked if self.asked => {
                    self.end();
                    Some(Ended {
                        code: None,
                        stdout: String::new(),
                    })
                }
                _ => None,
            }
        }
        fn terminate(&mut self) {
            self.record.terminates.fetch_add(1, Ordering::SeqCst);
            self.asked = true;
        }
        fn kill(&mut self) {
            self.record.kills.fetch_add(1, Ordering::SeqCst);
            self.end();
        }
    }

    pub(crate) struct FakePreparer {
        pub(crate) behaviour: Behaviour,
        pub(crate) record: Record,
    }

    impl FakePreparer {
        pub(crate) fn new(behaviour: Behaviour) -> Self {
            Self {
                behaviour,
                record: Record::default(),
            }
        }
    }

    impl Preparer for FakePreparer {
        fn start(&self, _spec: &PrepareSpec) -> io::Result<Box<dyn Preparation>> {
            self.record.starts.fetch_add(1, Ordering::SeqCst);
            self.record.alive.store(true, Ordering::SeqCst);
            self.record
                .events
                .lock()
                .unwrap()
                .push("preparation started".to_string());
            Ok(Box::new(FakePreparation {
                behaviour: self.behaviour.clone(),
                polls: 0,
                asked: false,
                record: self.record.clone(),
            }))
        }
    }

    /// The result line of a preparation that worked.
    pub(crate) fn success() -> Ended {
        Ended {
            code: Some(0),
            stdout: "{\"ok\":true,\"seconds\":4.2,\"provider\":\"metal\",\"device\":\"Apple M1 Pro\",\"sharplight\":\"0.3.3\"}\n".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::sync::atomic::Ordering;

    fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
            .map(String::as_str)
    }

    /// The helper's own tests (`src-llm-host-tests/ContractTests.cs`) check
    /// that it accepts exactly these arguments, read from the same file.
    #[test]
    fn the_preparation_s_arguments_are_the_contract() {
        let contract: Vec<&str> =
            include_str!("../../../src-llm-host-tests/Contract/prepare.args.txt")
                .lines()
                .collect();
        assert_eq!(arguments(Path::new("/data/models/llm/m.gguf")), contract);
    }

    #[test]
    fn the_preparation_loads_with_the_server_s_options_and_opens_no_port() {
        let model = Path::new("/data/models/llm/m.gguf");
        let args = arguments(model);
        assert_eq!(args.first().map(String::as_str), Some("--prepare"));
        assert_eq!(
            value_after(&args, "--model"),
            Some("/data/models/llm/m.gguf")
        );
        let server = super::super::server::arguments(&super::super::server::LaunchSpec {
            binary: PathBuf::from("/h/danywhere-llm-host"),
            model: model.to_path_buf(),
            api_key: "k".to_string(),
        });
        for flag in ["--ctx", "--slots", "--kv-tokens", "--kv-type"] {
            assert!(value_after(&args, flag).is_some(), "{flag} in {args:?}");
            assert_eq!(
                value_after(&args, flag),
                value_after(&server, flag),
                "{flag}"
            );
        }
        for flag in ["--listen", "--api-key", "--idle-timeout"] {
            assert!(!args.iter().any(|arg| arg == flag), "{flag} in {args:?}");
        }
        assert_eq!(
            args.last().map(String::as_str),
            Some("--exit-on-stdin-eof"),
            "it never outlives DanyWhere"
        );
    }

    /// A helper and a model file in `dir`.
    fn files(dir: &Path) -> (PathBuf, PathBuf) {
        let helper = dir.join("danywhere-llm-host");
        let model = dir.join("m.gguf");
        std::fs::write(&helper, b"helper").unwrap();
        std::fs::write(&model, b"weights").unwrap();
        (helper, model)
    }

    fn options() -> Vec<String> {
        vec!["--ctx".to_string(), "8192".to_string()]
    }

    #[test]
    fn a_preparation_is_due_until_its_marker_matches() {
        let dir = tempfile::tempdir().unwrap();
        let (helper, model) = files(dir.path());
        let marker = marker_path(&dir.path().join("sharplight"), &model);
        assert_eq!(
            marker,
            dir.path().join("sharplight/danywhere-prepared/m.gguf.json")
        );
        let current = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert!(is_due(&marker, &current), "no marker yet");
        write_marker(&marker, &current, "0.3.3+aeba63df9d").unwrap();
        assert!(!is_due(&marker, &current), "the marker matches");
        std::fs::write(&marker, b"{ not json").unwrap();
        assert!(is_due(&marker, &current), "an unreadable marker");
    }

    #[test]
    fn a_new_helper_model_system_or_option_makes_it_due_again() {
        let dir = tempfile::tempdir().unwrap();
        let (helper, model) = files(dir.path());
        let marker = marker_path(dir.path(), &model);
        let before = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        write_marker(&marker, &before, "0.3.3").unwrap();

        std::fs::write(&helper, b"a new helper").unwrap();
        let new_helper = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert!(is_due(&marker, &new_helper), "another helper");
        write_marker(&marker, &new_helper, "0.3.3").unwrap();

        // The apphost stays the same bytes; the assemblies next to it don't.
        let core = dir.path().join("Sharplight.Core.dll");
        std::fs::write(&core, b"sharplight 0.3.3").unwrap();
        let with_core = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert_eq!(with_core.helper.len(), 2, "{:?}", with_core.helper);
        assert!(is_due(&marker, &with_core), "the assemblies count");
        write_marker(&marker, &with_core, "0.3.3").unwrap();
        std::fs::write(&core, b"sharplight 0.3.4, longer").unwrap();
        let new_core = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert!(is_due(&marker, &new_core), "a new Sharplight");
        // The helper's own assembly is named after its executable
        // (AssemblyName danywhere-llm-host), found in Dev's check.
        let host = dir.path().join("danywhere-llm-host.dll");
        std::fs::write(&host, b"host").unwrap();
        let with_host = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert_eq!(with_host.helper.len(), 3, "{:?}", with_host.helper);
        write_marker(&marker, &with_host, "0.3.4").unwrap();
        assert!(!is_due(&marker, &with_host));
        std::fs::write(&host, b"a new build of the host").unwrap();
        let new_host = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert!(is_due(&marker, &new_host), "a new build of the helper");
        write_marker(&marker, &new_host, "0.3.4").unwrap();

        let new_system = Prepared::now(&helper, &model, "macos 27.0.1 26A431", options()).unwrap();
        assert!(is_due(&marker, &new_system), "another system build");

        let more = vec!["--ctx".to_string(), "16384".to_string()];
        let new_options = Prepared::now(&helper, &model, "macos 27.0 26A428", more).unwrap();
        assert!(is_due(&marker, &new_options), "other load options");

        std::fs::write(&model, b"other weights, longer").unwrap();
        let new_model = Prepared::now(&helper, &model, "macos 27.0 26A428", options()).unwrap();
        assert!(is_due(&marker, &new_model), "another model file");
    }

    #[test]
    fn a_marker_is_written_whole() {
        let dir = tempfile::tempdir().unwrap();
        let (helper, model) = files(dir.path());
        let marker = marker_path(&dir.path().join("deep/sharplight"), &model);
        let current = Prepared::now(&helper, &model, "linux 6.8", options()).unwrap();
        write_marker(&marker, &current, "0.3.3+aeba63df9d").unwrap();
        let read: Prepared = serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        assert_eq!(read, current);
        let json: Value = serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        assert_eq!(json["sharplight"], "0.3.3+aeba63df9d");
        let left: Vec<_> = std::fs::read_dir(marker.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left.len(), 1, "no partial file left: {left:?}");
    }

    #[test]
    fn a_successful_run_reports_what_it_prepared() {
        let ended = Ended {
            code: Some(0),
            stdout: "{\"ok\":true,\"seconds\":27.5,\"provider\":\"metal\",\"device\":\"Apple M1 Pro\",\"sharplight\":\"0.3.3\"}\n".to_string(),
        };
        assert_eq!(
            parse_outcome(&ended),
            Outcome::Prepared {
                seconds: 27.5,
                provider: "metal".to_string(),
                device: "Apple M1 Pro".to_string(),
                sharplight: "0.3.3".to_string(),
            }
        );
    }

    #[test]
    fn an_unreadable_result_is_unreadable_and_shows_its_beginning() {
        for stdout in [
            "this is not json\n".to_string(),
            "{\"ok\":tru\n".to_string(),
            "{\"seconds\":1}\n".to_string(),
            format!("{{broken {}\n", "x".repeat(300)),
        ] {
            let ended = Ended {
                code: Some(0),
                stdout: stdout.clone(),
            };
            match parse_outcome(&ended) {
                Outcome::Failed { error, message } => {
                    assert_eq!(error, "unreadable", "{stdout:?}");
                    assert!(message.contains("unreadable"), "{message}");
                    let begin: String = stdout.chars().take(8).collect();
                    assert!(message.contains(begin.trim_end()), "{message}");
                    assert!(message.chars().count() < 140, "{message}");
                }
                other => panic!("{stdout:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_failed_run_names_its_error() {
        let ended = Ended {
            code: Some(4),
            stdout: "{\"ok\":false,\"error\":\"does_not_fit\",\"message\":\"needs 9 GB\"}\n"
                .to_string(),
        };
        assert_eq!(
            parse_outcome(&ended),
            Outcome::Failed {
                error: "does_not_fit".to_string(),
                message: "needs 9 GB".to_string(),
            }
        );
    }

    #[test]
    fn without_a_result_line_the_exit_code_names_the_error() {
        for (code, error) in [
            (Some(2), "usage"),
            (Some(3), "model_unreadable"),
            (Some(4), "does_not_fit"),
            (Some(1), "failed"),
            (Some(0), "no_result"),
            (None, "ended_by_signal"),
        ] {
            let ended = Ended {
                code,
                stdout: String::new(),
            };
            match parse_outcome(&ended) {
                Outcome::Failed { error: got, .. } => assert_eq!(got, error, "{code:?}"),
                other => panic!("{code:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_run_ended_by_sigterm_is_a_failure() {
        let ended = Ended {
            code: Some(1),
            stdout: "{\"ok\":false,\"error\":\"load_failed\",\"message\":\"stopped (SIGTERM)\"}\n"
                .to_string(),
        };
        assert_eq!(
            parse_outcome(&ended),
            Outcome::Failed {
                error: "load_failed".to_string(),
                message: "stopped (SIGTERM)".to_string(),
            }
        );
    }

    #[test]
    fn an_ok_line_counts_only_with_exit_code_zero() {
        let ended = Ended {
            code: Some(1),
            stdout: success().stdout,
        };
        assert!(
            matches!(parse_outcome(&ended), Outcome::Failed { .. }),
            "{:?}",
            parse_outcome(&ended)
        );
    }

    #[tokio::test]
    async fn a_run_that_ends_by_itself_reports_its_end() {
        let preparer = FakePreparer::new(Behaviour::EndsAfter(2, success()));
        let process = preparer
            .start(&PrepareSpec {
                binary: PathBuf::from("/h"),
                model: PathBuf::from("/m"),
            })
            .unwrap();
        let (_cancel, cancelled) = tokio::sync::watch::channel(false);
        let end = run(process, cancelled, Duration::from_secs(1)).await;
        assert_eq!(end, RunEnd::Ended(success()));
        assert_eq!(preparer.record.terminates.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_cancelled_run_is_asked_to_end() {
        let preparer = FakePreparer::new(Behaviour::RunsUntilAsked);
        let record = preparer.record.clone();
        let process = preparer
            .start(&PrepareSpec {
                binary: PathBuf::from("/h"),
                model: PathBuf::from("/m"),
            })
            .unwrap();
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        let running = tokio::spawn(run(process, cancelled, Duration::from_secs(5)));
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert!(record.alive.load(Ordering::SeqCst), "it runs until asked");
        cancel.send(true).unwrap();
        let end = running.await.unwrap();
        assert_eq!(end, RunEnd::Cancelled { forced: false });
        assert_eq!(record.terminates.load(Ordering::SeqCst), 1);
        assert_eq!(record.kills.load(Ordering::SeqCst), 0);
        assert!(!record.alive.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_run_that_ignores_the_ask_is_ended_hard_after_the_grace_time() {
        let preparer = FakePreparer::new(Behaviour::IgnoresTheAsk);
        let record = preparer.record.clone();
        let process = preparer
            .start(&PrepareSpec {
                binary: PathBuf::from("/h"),
                model: PathBuf::from("/m"),
            })
            .unwrap();
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        cancel.send(true).unwrap();
        let started = std::time::Instant::now();
        let end = run(process, cancelled, Duration::from_millis(400)).await;
        assert_eq!(end, RunEnd::Cancelled { forced: true });
        assert!(started.elapsed() >= Duration::from_millis(400));
        assert_eq!(record.kills.load(Ordering::SeqCst), 1);
        assert!(!record.alive.load(Ordering::SeqCst));
    }

    /// A stand-in helper: writes its storage and arguments next to the
    /// storage, a progress line on stderr and `result` on stdout, then
    /// waits `wait` seconds (`trap_term`: it ignores SIGTERM meanwhile)
    /// and exits with `code`.
    #[cfg(unix)]
    fn helper_script(dir: &Path, result: &str, code: i32, wait: u32, trap_term: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("danywhere-llm-host");
        let trap = if trap_term { "trap '' TERM\n" } else { "" };
        danywhere_core::test_program::write(
            &path,
            &format!(
                "#!/bin/sh\n{trap}\
                 printf '%s\\n' \"$SHARPLIGHT_HOME\" \"$@\" > \"$SHARPLIGHT_HOME/../seen\"\n\
                 echo 'prepare: loading' >&2\n\
                 i=0\n\
                 while [ $i -lt {wait} ]; do sleep 1; i=$((i+1)); done\n\
                 echo '{result}'\n\
                 exit {code}\n"
            ),
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_real_helper_runs_with_its_storage_and_its_result_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let binary = helper_script(
            dir.path(),
            "{\"ok\":true,\"seconds\":1.5,\"provider\":\"metal\",\"device\":\"M1\",\"sharplight\":\"0.3.3\"}",
            0,
            0,
            false,
        );
        let preparer = ProcessPreparer {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let spec = PrepareSpec {
            binary,
            model: PathBuf::from("/m/model.gguf"),
        };
        let process = preparer.start(&spec).unwrap();
        let (_cancel, cancelled) = tokio::sync::watch::channel(false);
        let end = run(process, cancelled, Duration::from_secs(5)).await;
        let RunEnd::Ended(ended) = end else {
            panic!("{end:?}");
        };
        assert!(
            matches!(parse_outcome(&ended), Outcome::Prepared { .. }),
            "{ended:?}"
        );
        let seen = std::fs::read_to_string(dir.path().join("seen")).unwrap();
        let seen: Vec<&str> = seen.lines().collect();
        assert_eq!(seen[0], dir.path().join("sharplight").to_string_lossy());
        assert_eq!(seen[1], "--prepare");
        assert!(seen.contains(&"/m/model.gguf"), "{seen:?}");
        let log = std::fs::read_to_string(preparer.log_file()).unwrap();
        assert!(log.contains("prepare: loading"), "{log}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_real_helper_ends_when_asked_or_is_ended_hard() {
        for (trap_term, forced) in [(false, false), (true, true)] {
            let dir = tempfile::tempdir().unwrap();
            let binary = helper_script(dir.path(), "{\"ok\":true}", 0, 30, trap_term);
            let preparer = ProcessPreparer {
                log_dir: dir.path().join("logs"),
                sharplight_home: dir.path().join("sharplight"),
            };
            let process = preparer
                .start(&PrepareSpec {
                    binary,
                    model: PathBuf::from("/m/model.gguf"),
                })
                .unwrap();
            let (cancel, cancelled) = tokio::sync::watch::channel(false);
            let running = tokio::spawn(run(process, cancelled, Duration::from_millis(800)));
            // Until the script has set its trap.
            let seen = dir.path().join("seen");
            let waited = std::time::Instant::now();
            while !seen.exists() && waited.elapsed() < Duration::from_secs(5) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let started = std::time::Instant::now();
            cancel.send(true).unwrap();
            let end = running.await.unwrap();
            assert_eq!(end, RunEnd::Cancelled { forced }, "trap {trap_term}");
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "trap {trap_term}"
            );
        }
    }

    #[test]
    fn the_system_s_build_is_known() {
        let build = os_build();
        assert!(build.starts_with(std::env::consts::OS), "{build}");
        #[cfg(target_os = "macos")]
        assert!(
            build.split_whitespace().count() >= 3,
            "version and build: {build}"
        );
    }
}

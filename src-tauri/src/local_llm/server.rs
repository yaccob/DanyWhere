//! DanyWhere: the server process that runs the local model, the Sharplight
//! helper `danywhere-llm-host` ([`super::engine`]).
//!
//! DanyWhere starts it when a request first needs it, on `127.0.0.1` with a
//! free port and a key of its own for each start, waits until it answers
//! its health path, and keeps it for every request after that. It stops it
//! when another model or helper is wanted, when its model's file is deleted
//! ([`LocalServer::delete_model`], `server/deleting.rs`) and when DanyWhere
//! quits; the helper also ends by itself when its standard input closes,
//! so it never outlives a DanyWhere that crashed. The server itself unloads
//! the model after [`IDLE_UNLOAD`] without requests and loads it again with
//! the next one; the warm-up at the start of a recording (`model_warmup`)
//! makes that fall into the speaking time.

use super::activity::{Asker, Change, LocalModelActivity, Shown, State};
use super::engine::{HEALTH_PATH, SHARPLIGHT_HOST};
use super::prepare::{Outcome, PrepareSpec, Preparer, RunEnd};
use super::prewarm::Warmed;
use super::read_ahead::ReadAhead;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Context for frame, prompts, context block, dictation and answer: the
/// user's own prompt is about 1300 tokens, a full context block about 1300.
/// The number lives in the core, which sizes the answer by it
/// (`llm_timeouts::local_answer_limit`).
pub const CONTEXT_TOKENS: u32 = danywhere_core::llm_timeouts::LOCAL_CONTEXT_TOKENS;

/// The server unloads the model after this long without a request.
pub const IDLE_UNLOAD: Duration = Duration::from_secs(30 * 60);

/// How long loading may take before the start counts as failed: a model
/// read from a slow disk for the first time.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(180);

/// Sharplight's slots: one for each of the two prompts warmed up ahead
/// (`super::prewarm`), so that both keep their cached start. (Since
/// Sharplight #714/#745 one slot reuses the cached start too; with
/// DanyWhere's requests one slot was no faster and used no less memory,
/// sidecar note `2026-12-02_1105_sharplight-neuerungen-umfang`.) The
/// preparation compiles for this many, so the server must use as many.
pub const SHARPLIGHT_SLOTS: u32 = 2;

/// The variable that gives the Sharplight helper its storage. Without it,
/// Sharplight follows the `storage.json` of an installed Sharplight Studio.
pub const SHARPLIGHT_HOME_VAR: &str = "SHARPLIGHT_HOME";

/// How to start one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub binary: PathBuf,
    pub model: PathBuf,
    pub port: u16,
    pub api_key: String,
}

/// Where a running server answers.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// `http://127.0.0.1:<port>/v1`, as a provider's base URL.
    pub base_url: String,
    pub api_key: String,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

/// The helper's arguments for `spec` (its contract, sidecar note
/// `2026-12-01_0914_sharplight-einbinden`): only this computer can reach it,
/// with a key; the context, two slots, the KV cache in 8 bits; it unloads
/// the model after [`IDLE_UNLOAD`] and ends when its standard input closes.
/// It limits an answer to 2048 tokens by itself: a local model can run away
/// and write until the request times out.
pub fn arguments(spec: &LaunchSpec) -> Vec<String> {
    let mut args = Vec::new();
    for (flag, value) in [
        ("--model", spec.model.to_string_lossy().into_owned()),
        ("--listen", format!("http://127.0.0.1:{}", spec.port)),
        ("--api-key", spec.api_key.clone()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args.extend(load_options());
    args.push("--idle-timeout".to_string());
    args.push(IDLE_UNLOAD.as_secs().to_string());
    args.push("--exit-on-stdin-eof".to_string());
    args
}

/// How the helper loads the model: the context, two slots, the KV cache in
/// 8 bits. The server and the preparation (`super::prepare`) load alike, and
/// a preparation's marker records them.
pub fn load_options() -> Vec<String> {
    let mut args = Vec::new();
    for (flag, value) in [
        ("--ctx", CONTEXT_TOKENS.to_string()),
        ("--slots", SHARPLIGHT_SLOTS.to_string()),
        ("--kv-tokens", CONTEXT_TOKENS.to_string()),
        ("--kv-type", "q8_0".to_string()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args
}

/// The variable that makes macOS's allocator give freed memory back to the
/// system at once. Without it, macOS 27's allocator keeps what Slang and
/// the Metal compiler freed after loading a model, about 550 MiB, until
/// memory runs short (Sharplight #809, its `docs/c-api.md`, "Native heap
/// (macOS)"); a running process can't change that any more.
pub const MALLOC_SPACE_EFFICIENT_VAR: &str = "MallocSpaceEfficient";

/// The variables the helper is started with on `os` (as in
/// `std::env::consts::OS`): its own storage `sharplight_home`
/// ([`SHARPLIGHT_HOME_VAR`]), and on macOS [`MALLOC_SPACE_EFFICIENT_VAR`].
pub fn environment_on(os: &str, sharplight_home: &Path) -> Vec<(&'static str, OsString)> {
    let mut variables = vec![(SHARPLIGHT_HOME_VAR, sharplight_home.as_os_str().to_owned())];
    if os == "macos" {
        variables.push((MALLOC_SPACE_EFFICIENT_VAR, OsString::from("1")));
    }
    variables
}

/// [`environment_on`] this computer's system.
pub fn environment(sharplight_home: &Path) -> Vec<(&'static str, OsString)> {
    environment_on(std::env::consts::OS, sharplight_home)
}

/// Gives `command`, a start of the helper, its variables ([`environment`])
/// and creates its storage `sharplight_home`.
pub fn apply_environment(
    command: &mut std::process::Command,
    sharplight_home: &Path,
) -> io::Result<()> {
    for (name, value) in environment(sharplight_home) {
        command.env(name, value);
    }
    std::fs::create_dir_all(sharplight_home)
}

/// A port on `127.0.0.1` that is free now.
fn free_port() -> io::Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// A new key for one start: 32 random bytes as hex.
fn new_api_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("No random key: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// How often the health path is asked while the model loads.
const HEALTH_POLL: Duration = Duration::from_millis(200);

/// Waits until the server at `port` answers [`HEALTH_PATH`] with 200.
/// Fails when `process` ends or `timeout` passes.
async fn wait_healthy(
    port: u16,
    process: &mut dyn Process,
    timeout: Duration,
) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}{HEALTH_PATH}");
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    loop {
        if !process.is_running() {
            return Err("The local model's server ended while it was loading".to_string());
        }
        if let Ok(response) = client.get(&url).send().await {
            if response.status().is_success() {
                return Ok(());
            }
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "The local model's server did not answer within {} s",
                timeout.as_secs()
            ));
        }
        tokio::time::sleep(HEALTH_POLL).await;
    }
}

/// A started server process.
pub trait Process: Send {
    /// Whether it still runs.
    fn is_running(&mut self) -> bool;
    /// Ends it and waits for it.
    fn stop(&mut self);
}

/// Starts server processes; tests start a stand-in.
pub trait Launcher: Send + Sync {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>>;
}

/// Starts the real helper, its output into `<log_dir>/danywhere-llm-host.log`
/// (the last start only).
pub struct ProcessLauncher {
    pub log_dir: PathBuf,
    /// Sharplight's own storage ([`SHARPLIGHT_HOME_VAR`]).
    pub sharplight_home: PathBuf,
}

impl ProcessLauncher {
    /// The helper's log.
    pub fn log_file(&self) -> PathBuf {
        self.log_dir.join(format!("{SHARPLIGHT_HOST}.log"))
    }

    /// Holds the helper's process id while it runs, so a DanyWhere that
    /// crashed can end it at the next start ([`end_stale`]).
    pub fn pid_file(&self) -> PathBuf {
        self.log_dir.join(format!("{SHARPLIGHT_HOST}.pid"))
    }
}

impl Launcher for ProcessLauncher {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
        std::fs::create_dir_all(&self.log_dir)?;
        let log = std::fs::File::create(self.log_file())?;
        let mut command = std::process::Command::new(&spec.binary);
        command
            .args(arguments(spec))
            .stdout(log.try_clone()?)
            .stderr(log);
        apply_environment(&mut command, &self.sharplight_home)?;
        // The helper ends when its input closes: the pipe stays open as
        // long as the child is held, and closes with DanyWhere.
        command.stdin(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for a helper of a windowed app.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn()?;
        let pid_file = self.pid_file();
        let _ = std::fs::write(&pid_file, child.id().to_string());
        Ok(Box::new(ChildProcess { child, pid_file }))
    }
}

struct ChildProcess {
    child: std::process::Child,
    pid_file: PathBuf,
}

impl Process for ChildProcess {
    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(&mut self) {
        if self.is_running() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.pid_file);
    }
}

impl Drop for ChildProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Whether `name`, a process's name as `ps -o comm=` gives it, is the
/// helper: macOS gives the executable's path, Linux its file name cut to
/// 15 bytes. Only [`end_stale`] on Unix asks; its tests run everywhere.
#[cfg(any(unix, test))]
pub fn is_helper_process(name: &str) -> bool {
    /// Linux's limit on a process's name (`TASK_COMM_LEN` - 1).
    const LINUX_NAME_BYTES: usize = 15;
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let file = file.strip_suffix(".exe").unwrap_or(file);
    file == SHARPLIGHT_HOST
        // A cut name is a bare one: Linux gives no path.
        || (name == file
            && file.len() == LINUX_NAME_BYTES
            && SHARPLIGHT_HOST.len() > LINUX_NAME_BYTES
            && SHARPLIGHT_HOST.starts_with(file))
}

/// Ends a helper that a DanyWhere before this one started and left running
/// (it was killed before the helper saw its input close): the process in
/// `pid_file`, if it is still the helper ([`is_helper_process`]).
pub fn end_stale(pid_file: &Path) {
    let Ok(text) = std::fs::read_to_string(pid_file) else {
        return;
    };
    let _ = std::fs::remove_file(pid_file);
    let Ok(pid) = text.trim().parse::<u32>() else {
        return;
    };
    #[cfg(unix)]
    {
        let name = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .unwrap_or_default();
        if is_helper_process(&name) {
            log::info!("Ending the local model's server {pid} left from before");
            // SAFETY: kill(2) with a process id read from our own file; it
            // only sends a signal.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    // Elsewhere (Windows) the helper ends with its input.
    #[cfg(not(unix))]
    let _ = pid;
}

/// Starts the helper `binary` with `model` and waits until it answers its
/// health path; stops it when it doesn't within `health_timeout`.
async fn start(
    launcher: &dyn Launcher,
    binary: &Path,
    model: &Path,
    health_timeout: Duration,
) -> Result<Running, String> {
    let spec = LaunchSpec {
        binary: binary.to_path_buf(),
        model: model.to_path_buf(),
        port: free_port().map_err(|error| format!("No free port: {error}"))?,
        api_key: new_api_key()?,
    };
    log::info!(
        "Starting the local model's server on port {} with {}",
        spec.port,
        model.display()
    );
    let started = std::time::Instant::now();
    let mut process = launcher
        .launch(&spec)
        .map_err(|error| format!("The local model's server did not start: {error}"))?;
    if let Err(error) = wait_healthy(spec.port, process.as_mut(), health_timeout).await {
        process.stop();
        return Err(error);
    }
    log::info!(
        "The local model's server is ready after {:?}",
        started.elapsed()
    );
    Ok(Running {
        process,
        endpoint: Endpoint {
            base_url: format!("http://127.0.0.1:{}/v1", spec.port),
            api_key: spec.api_key,
        },
        binary: binary.to_path_buf(),
        model: model.to_path_buf(),
        warmed: Warmed::default(),
        last_used: Instant::now(),
        prompt_read: None,
    })
}

struct Running {
    process: Box<dyn Process>,
    endpoint: Endpoint,
    binary: PathBuf,
    model: PathBuf,
    /// The fixed prompts this server has read (`super::prewarm`).
    warmed: Warmed,
    /// When a request last asked for it (`ensure`): it unloads the model
    /// [`IDLE_UNLOAD`] after.
    last_used: Instant,
    /// When it last finished reading a fixed prompt
    /// ([`LocalServer::note_warmed`]); `None` since it loaded the model.
    prompt_read: Option<Instant>,
}

/// The preparation that runs now (`super::prepare`), as a request that
/// needs the server ends it: the ask to end, and whether it has.
struct Preparing {
    cancel: tokio::sync::watch::Sender<bool>,
    ended: tokio::sync::watch::Receiver<bool>,
    /// The model file it prepares.
    model: PathBuf,
}

/// Frees the preparation's place, notes its end in the activity and says
/// that it has ended, when dropped.
struct PreparingEnds<'a> {
    slot: &'a std::sync::Mutex<Option<Preparing>>,
    activity: &'a tokio::sync::watch::Sender<State>,
    ends: tokio::sync::watch::Sender<bool>,
    model: PathBuf,
}

impl Drop for PreparingEnds<'_> {
    fn drop(&mut self) {
        lock(self.slot).take();
        apply(
            self.activity,
            Change::PreparationEnded {
                model: self.model.clone(),
                failure: None,
            },
        );
        let _ = self.ends.send(true);
    }
}

/// Applies `change` to the activity in `activity` ([`super::activity`]),
/// telling whoever follows it only when something changed.
fn apply(activity: &tokio::sync::watch::Sender<State>, change: Change) {
    activity.send_if_modified(|state| state.apply(change, Instant::now()));
}

/// A request someone waits for, counted in the activity while it lives
/// (also when it gives up: its future is dropped).
struct Waits<'a>(&'a tokio::sync::watch::Sender<State>);

impl<'a> Waits<'a> {
    fn begin(activity: &'a tokio::sync::watch::Sender<State>) -> Self {
        activity.send_modify(|state| state.waiting += 1);
        Self(activity)
    }
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        self.0
            .send_modify(|state| state.waiting = state.waiting.saturating_sub(1));
    }
}

/// Why a preparation that ended failed, if it did.
fn preparation_failure(end: &RunEnd) -> Option<String> {
    match end {
        RunEnd::Ended(ended) => match super::prepare::parse_outcome(ended) {
            Outcome::Failed { error, message } => Some(format!("{error}: {message}")),
            Outcome::Prepared { .. } => None,
        },
        RunEnd::Cancelled { .. } => None,
    }
}

/// `mutex`'s guard, also after a panic elsewhere held it.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// How [`LocalServer::prepare`] went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareRun {
    /// It ran until it ended or was ended.
    Ran(RunEnd),
    /// A server runs or starts now: it has loaded the model itself.
    ServerBusy,
    /// Another preparation runs.
    AlreadyPreparing,
    /// No preparer was given (`LocalServer::with_preparer`).
    NoPreparer,
    /// Its model's file is being deleted, or a deletion of it began since
    /// the preparation looked at the file ([`Seen`]).
    Deleted,
    /// The helper didn't start.
    DidNotStart(String),
}

/// The one local server, and the one preparation, which never runs next to
/// it (both load the model: twice 7 GB on a 16 GB Mac). Both live here, in
/// the one place that starts helpers, so that a request can end the
/// preparation before its server starts.
pub struct LocalServer {
    launcher: std::sync::Arc<dyn Launcher>,
    running: std::sync::Arc<tokio::sync::Mutex<Option<Running>>>,
    health_timeout: Duration,
    preparer: Option<std::sync::Arc<dyn Preparer>>,
    preparing: std::sync::Arc<std::sync::Mutex<Option<Preparing>>>,
    read_ahead: Option<std::sync::Arc<dyn ReadAhead>>,
    /// What the model is doing ([`super::activity`]), for whoever follows it.
    activity: std::sync::Arc<tokio::sync::watch::Sender<State>>,
    /// The model files being deleted and the file the server's place is
    /// for ([`deleting`]).
    deletions: std::sync::Mutex<deleting::Deletions>,
    /// Whom to tell that the model has just been loaded
    /// ([`Self::when_loaded`]).
    loaded_hook: std::sync::Mutex<Option<LoadedHook>>,
}

/// What [`LocalServer::when_loaded`] is given.
type LoadedHook = std::sync::Arc<dyn Fn() + Send + Sync>;

impl LocalServer {
    pub fn new(launcher: Box<dyn Launcher>, health_timeout: Duration) -> Self {
        Self {
            launcher: std::sync::Arc::from(launcher),
            running: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            health_timeout,
            preparer: None,
            preparing: std::sync::Arc::new(std::sync::Mutex::new(None)),
            read_ahead: None,
            activity: std::sync::Arc::new(tokio::sync::watch::channel(State::default()).0),
            deletions: std::sync::Mutex::new(deleting::Deletions::default()),
            loaded_hook: std::sync::Mutex::new(None),
        }
    }

    /// Has `hook` called each time the model has just been loaded and read
    /// through: when a server reads its first prompt after loading the
    /// model ([`Self::note_warmed`]). The load takes about 7 GB at once, so
    /// whoever holds memory beside it may have lost it by then (the live
    /// preview's model, `danywhere_core::live_preview`). `hook` runs on the
    /// task that noted the prompt and must return at once.
    pub fn when_loaded(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.loaded_hook) = Some(std::sync::Arc::new(hook));
    }

    /// Follows what the model is doing ([`super::activity::follow`]).
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<State> {
        self.activity.subscribe()
    }

    /// What the model is doing at `now`, and which model file that is:
    /// ready only while the helper still runs and holds it (it unloads it
    /// after [`IDLE_UNLOAD`] by itself).
    pub fn activity_at(&self, now: Instant) -> Shown {
        let shown = super::activity::shown(&self.activity.borrow(), now);
        if shown.activity == LocalModelActivity::Ready {
            // A start or a request holds the lock only briefly once ready.
            if let Ok(mut running) = self.running.try_lock() {
                if !running
                    .as_mut()
                    .is_some_and(|running| running.process.is_running())
                {
                    return Shown {
                        request_waits: shown.request_waits,
                        ..Shown::idle()
                    };
                }
            }
        }
        shown
    }

    /// This server with `reader` reading the model's file while a helper
    /// loads it ([`super::read_ahead`]).
    pub fn with_read_ahead(mut self, reader: Box<dyn ReadAhead>) -> Self {
        self.read_ahead = Some(std::sync::Arc::from(reader));
        self
    }

    /// This server with `preparer` for its preparations ([`Self::prepare`]).
    pub fn with_preparer(mut self, preparer: Box<dyn Preparer>) -> Self {
        self.preparer = Some(std::sync::Arc::from(preparer));
        self
    }

    /// [`Self::prepare_seen`] for one that looks at the file now.
    #[cfg(test)]
    pub async fn prepare(&self, spec: &PrepareSpec, grace: Duration) -> PrepareRun {
        self.prepare_seen(spec, grace, self.seen(&spec.model)).await
    }

    /// Runs one preparation as `spec` says, unless a server runs or starts
    /// now, another preparation runs, or its file is being deleted or a
    /// deletion of it began since `seen` (taken before the file was looked
    /// at, [`Self::seen`]). A request that needs the server meanwhile ends
    /// it ([`Self::ensure_seen`]): asked to end, and `grace` later ended
    /// hard.
    pub async fn prepare_seen(
        &self,
        spec: &PrepareSpec,
        grace: Duration,
        seen: Seen,
    ) -> PrepareRun {
        let Some(preparer) = self.preparer.clone() else {
            return PrepareRun::NoPreparer;
        };
        let (process, cancelled, ends) = {
            // A start holds the lock while the model loads: that server
            // prepares it itself.
            let Ok(mut running) = self.running.try_lock() else {
                return PrepareRun::ServerBusy;
            };
            if running
                .as_mut()
                .is_some_and(|running| running.process.is_running())
            {
                return PrepareRun::ServerBusy;
            }
            let mut slot = lock(&self.preparing);
            if slot.is_some() {
                return PrepareRun::AlreadyPreparing;
            }
            // Checked while the preparation's place is held: a deletion that
            // begins after this finds the preparation there and ends it.
            if !lock(&self.deletions).allows(&spec.model, seen) {
                return PrepareRun::Deleted;
            }
            let process = match preparer.start(spec) {
                Ok(process) => process,
                Err(error) => {
                    let error = error.to_string();
                    apply(
                        &self.activity,
                        Change::PreparationEnded {
                            model: spec.model.clone(),
                            failure: Some(error.clone()),
                        },
                    );
                    return PrepareRun::DidNotStart(error);
                }
            };
            let (cancel, cancelled) = tokio::sync::watch::channel(false);
            let (ends, ended) = tokio::sync::watch::channel(false);
            *slot = Some(Preparing {
                cancel,
                ended,
                model: spec.model.clone(),
            });
            apply(
                &self.activity,
                Change::PreparationBegins {
                    model: spec.model.clone(),
                },
            );
            (process, cancelled, ends)
        };
        // Frees the place and says it has ended once the process has, also
        // when this future is dropped (its process then ends with it).
        let _freed = PreparingEnds {
            slot: &self.preparing,
            activity: &self.activity,
            ends,
            model: spec.model.clone(),
        };
        // Read alongside the load; dropped with the run, it stops.
        let _reading = self
            .read_ahead
            .clone()
            .map(|reader| super::read_ahead::begin(reader, spec.model.clone()));
        let end = super::prepare::run(process, cancelled, grace).await;
        if let Some(failure) = preparation_failure(&end) {
            apply(
                &self.activity,
                Change::PreparationEnded {
                    model: spec.model.clone(),
                    failure: Some(failure),
                },
            );
        }
        PrepareRun::Ran(end)
    }

    /// Ends the preparation that runs, if one does, and waits until it has.
    async fn end_preparation(&self) {
        let Some(preparing) = lock(&self.preparing).take() else {
            return;
        };
        log::info!("The local model is needed: ending its preparation first");
        Self::end(preparing).await;
    }

    /// Asks `preparing` to end and waits until it has.
    async fn end(preparing: Preparing) {
        let _ = preparing.cancel.send(true);
        let mut ended = preparing.ended;
        let _ = ended.wait_for(|ended| *ended).await;
    }

    /// Notes that the server running `model` has read the fixed prompt
    /// `key` (a warm-up, `super::prewarm::prompt_key`).
    pub async fn note_warmed(&self, model: &Path, key: u64) {
        self.note_warmed_at(model, key, Instant::now()).await;
    }

    /// [`Self::note_warmed`] at `now`. A server that has read no prompt
    /// since it loaded its model (it is new, or it read its last one so long
    /// ago that the helper has unloaded the model since,
    /// `super::prewarm::still_loaded`) has just loaded it and read it
    /// through for this one: whoever asked to hear of that is told
    /// ([`Self::when_loaded`]).
    pub async fn note_warmed_at(&self, model: &Path, key: u64, now: Instant) {
        let loaded = {
            let mut running = self.running.lock().await;
            let Some(running) = running.as_mut().filter(|running| running.model == model) else {
                return;
            };
            let loaded = !running
                .prompt_read
                .is_some_and(|read| super::prewarm::still_loaded(read, now));
            running.prompt_read = Some(now);
            running.warmed.note(key);
            running.last_used = Instant::now();
            apply(&self.activity, Change::Used);
            loaded
        };
        if loaded {
            let hook = lock(&self.loaded_hook).clone();
            if let Some(hook) = hook {
                hook();
            }
        }
    }

    /// Whether the server running `model` has read the fixed prompt `key`
    /// and still holds it: it runs, it read it among its last
    /// [`SHARPLIGHT_SLOTS`] prompts, and it hasn't unloaded the model since.
    /// `false` while a server starts.
    pub fn warmed_recently(&self, model: &Path, key: u64) -> bool {
        let Ok(mut running) = self.running.try_lock() else {
            return false;
        };
        let Some(running) = running.as_mut().filter(|running| running.model == model) else {
            return false;
        };
        running.process.is_running()
            && super::prewarm::still_loaded(running.last_used, Instant::now())
            && running.warmed.holds(key)
    }

    /// [`Self::ensure_seen`] for a request that looks at the file now.
    #[cfg(test)]
    pub async fn ensure(
        &self,
        binary: &Path,
        model: &Path,
        asker: Asker,
    ) -> Result<Endpoint, String> {
        self.ensure_seen(binary, model, asker, self.seen(model))
            .await
    }

    /// The endpoint of the helper `binary` running `model`: the running one,
    /// or a new one once it answers its health path. A server that has ended
    /// or runs another model or helper is replaced.
    ///
    /// A start runs as a task of its own: when the request that started it
    /// gives up (cancelled, or the warm-up's limit), the server goes on
    /// loading, and the next request finds it. The post-processing time
    /// limit doesn't count the start (`llm_timeouts::within_limit_once_ready`);
    /// the start is bounded by `health_timeout`.
    ///
    /// `asker` says whether someone waits for the answer
    /// ([`LocalModelActivity`]'s `request_waits`).
    ///
    /// `seen` is what the request saw of `model`'s deletions before it
    /// looked at the file ([`Self::seen`]): when the file is being deleted
    /// or a deletion of it began since, the request is refused and nothing
    /// starts.
    pub async fn ensure_seen(
        &self,
        binary: &Path,
        model: &Path,
        asker: Asker,
        seen: Seen,
    ) -> Result<Endpoint, String> {
        // A request that looked while its file goes, or before a deletion
        // that began since, doesn't wait for the server's place.
        if !lock(&self.deletions).allows(model, seen) {
            return Err(deleting::DELETED.to_string());
        }
        // Counted from before the lock: a start another request or a
        // warm-up began holds it while the model loads.
        let _waits = (asker == Asker::Request).then(|| Waits::begin(&self.activity));
        let mut running = self.running.clone().lock_owned().await;
        // A deletion that began while it waited wins.
        if !lock(&self.deletions).allows(model, seen) {
            return Err(deleting::DELETED.to_string());
        }
        if let Some(current) = running.as_mut() {
            if current.binary == binary && current.model == model && current.process.is_running() {
                current.last_used = Instant::now();
                apply(&self.activity, Change::Used);
                return Ok(current.endpoint.clone());
            }
        }
        if let Some(mut old) = running.take() {
            old.process.stop();
        }
        {
            // The place is for `model` from now on, said only once the old
            // server has stopped: a deletion of another file no longer
            // waits for this start. One of `model` that began while the old
            // server stopped wins.
            let mut deletions = lock(&self.deletions);
            if !deletions.allows(model, seen) {
                deletions.place = None;
                drop(deletions);
                apply(&self.activity, Change::Stopped);
                return Err(deleting::DELETED.to_string());
            }
            deletions.place = Some(model.to_path_buf());
        }
        // Loading from here on, also while a preparation ends for it.
        apply(
            &self.activity,
            Change::LoadBegins {
                model: model.to_path_buf(),
            },
        );
        // A preparation loads the model too: it ends before the server
        // starts (user, 2026-12-01).
        self.end_preparation().await;
        let launcher = self.launcher.clone();
        let health_timeout = self.health_timeout;
        let read_ahead = self.read_ahead.clone();
        let activity = self.activity.clone();
        let (binary, model) = (binary.to_path_buf(), model.to_path_buf());
        tokio::spawn(async move {
            // Read alongside the load; dropped, it stops, ready or not.
            let reading = read_ahead.map(|reader| super::read_ahead::begin(reader, model.clone()));
            let started = start(launcher.as_ref(), &binary, &model, health_timeout).await;
            drop(reading);
            let started = match started {
                Ok(started) => started,
                Err(error) => {
                    apply(&activity, Change::LoadFailed(error.clone()));
                    return Err(error);
                }
            };
            let endpoint = started.endpoint.clone();
            *running = Some(started);
            apply(&activity, Change::Loaded);
            Ok(endpoint)
        })
        .await
        .map_err(|error| {
            let error = format!("The local model's server did not start: {error}");
            apply(&self.activity, Change::LoadFailed(error.clone()));
            error
        })?
    }

    /// Stops the server, if one runs, and ends a preparation, whatever model
    /// they use (the app deletes a model with [`Self::delete_model`]).
    #[cfg(test)]
    pub async fn stop(&self) {
        self.end_preparation().await;
        let mut running = self.running.lock().await;
        if let Some(mut running) = running.take() {
            running.process.stop();
        }
        lock(&self.deletions).place = None;
        drop(running);
        apply(&self.activity, Change::Stopped);
    }

    /// Stops the server without waiting for a request that holds it (on
    /// quit). A preparation is asked to end; it also ends when DanyWhere's
    /// end closes its input.
    pub fn stop_now(&self) {
        if let Some(preparing) = lock(&self.preparing).take() {
            let _ = preparing.cancel.send(true);
        }
        if let Ok(mut running) = self.running.try_lock() {
            if let Some(mut running) = running.take() {
                running.process.stop();
            }
            lock(&self.deletions).place = None;
        }
        apply(&self.activity, Change::Stopped);
    }

    /// Whether a server is running now.
    #[cfg(test)]
    pub async fn is_running(&self) -> bool {
        let mut running = self.running.lock().await;
        match running.as_mut() {
            Some(running) => running.process.is_running(),
            None => false,
        }
    }

    #[cfg(test)]
    async fn endpoint_and_model(&self) -> Option<(Endpoint, PathBuf)> {
        self.running
            .lock()
            .await
            .as_ref()
            .map(|running| (running.endpoint.clone(), running.model.clone()))
    }
}

/// Deleting a model's file while the server and a preparation may use it.
mod deleting;
pub use deleting::Seen;

/// A stand-in for a server (`server/testing.rs`).
#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::sync::atomic::Ordering;

    fn spec() -> LaunchSpec {
        LaunchSpec {
            binary: PathBuf::from(HOST),
            model: PathBuf::from("/Users/a/Library/Application Support/x/models/llm/m.gguf"),
            port: 54321,
            api_key: "k3y".to_string(),
        }
    }

    fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| arg == flag)
            .and_then(|at| args.get(at + 1))
            .map(String::as_str)
    }

    #[test]
    fn the_server_listens_only_on_this_computer_with_a_key() {
        let args = arguments(&spec());
        assert_eq!(
            value_after(&args, "--listen"),
            Some("http://127.0.0.1:54321")
        );
        assert_eq!(value_after(&args, "--api-key"), Some("k3y"));
        assert!(!args.iter().any(|arg| arg.contains("0.0.0.0")));
    }

    #[test]
    fn the_server_runs_the_model_as_the_helper_s_contract_says() {
        let args = arguments(&spec());
        assert_eq!(
            value_after(&args, "--model"),
            Some("/Users/a/Library/Application Support/x/models/llm/m.gguf")
        );
        assert_eq!(value_after(&args, "--ctx"), Some("8192"));
        assert_eq!(value_after(&args, "--slots"), Some("2"));
        assert_eq!(value_after(&args, "--kv-tokens"), Some("8192"));
        assert_eq!(value_after(&args, "--kv-type"), Some("q8_0"));
        assert_eq!(value_after(&args, "--idle-timeout"), Some("1800"));
        assert_eq!(args.last().map(String::as_str), Some("--exit-on-stdin-eof"));
    }

    /// The helper's own tests (`src-llm-host-tests/ContractTests.cs`) check
    /// that it accepts exactly these arguments, read from the same file.
    #[test]
    fn the_server_s_arguments_are_the_helper_s_contract() {
        let contract: Vec<&str> =
            include_str!("../../../src-llm-host-tests/Contract/serve.args.txt")
                .lines()
                .collect();
        assert_eq!(arguments(&spec()), contract);
    }

    #[test]
    fn the_helper_gets_storage_of_its_own() {
        let home = Path::new("/data/com.yaccob.danywhere/sharplight");
        for os in ["macos", "windows", "linux"] {
            assert!(
                environment_on(os, home)
                    .contains(&("SHARPLIGHT_HOME", home.as_os_str().to_owned())),
                "{os}"
            );
        }
    }

    // Sharplight #809: under macOS 27 the allocator keeps about 550 MiB
    // that Slang and the Metal compiler freed after a preparation, unless
    // the process starts with this variable.
    #[test]
    fn on_a_mac_the_helper_gives_freed_memory_back_at_once() {
        let home = Path::new("/data/com.yaccob.danywhere/sharplight");
        assert!(environment_on("macos", home).contains(&("MallocSpaceEfficient", "1".into())));
    }

    #[test]
    fn elsewhere_the_helper_starts_with_its_storage_only() {
        let home = Path::new("/data/com.yaccob.danywhere/sharplight");
        for os in ["windows", "linux"] {
            assert_eq!(
                environment_on(os, home),
                vec![("SHARPLIGHT_HOME", home.as_os_str().to_owned())],
                "{os}"
            );
        }
    }

    #[test]
    fn a_start_of_the_helper_gets_every_variable_and_its_storage() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("sharplight");
        let mut command = std::process::Command::new("true");
        apply_environment(&mut command, &home).unwrap();
        assert!(home.is_dir());
        let set: Vec<(OsString, OsString)> = command
            .get_envs()
            .map(|(name, value)| (name.to_owned(), value.unwrap_or_default().to_owned()))
            .collect();
        let wanted: Vec<(OsString, OsString)> = environment(&home)
            .into_iter()
            .map(|(name, value)| (OsString::from(name), value))
            .collect();
        assert_eq!(set.len(), wanted.len());
        for pair in wanted {
            assert!(set.contains(&pair), "{pair:?}");
        }
    }

    #[tokio::test]
    async fn a_started_server_is_used_again() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let first = server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        let second = server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(launches.load(Ordering::SeqCst), 1);
        assert!(first.base_url.starts_with("http://127.0.0.1:"));
        assert!(first.base_url.ends_with("/v1"));
        assert!(first.api_key.len() >= 32);
        assert!(server.is_running().await);
    }

    #[tokio::test]
    async fn the_start_waits_while_the_model_loads() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(3));
        let server = server(launcher, Duration::from_secs(10));
        let endpoint = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await;
        assert!(endpoint.is_ok(), "{endpoint:?}");
    }

    #[tokio::test]
    async fn the_launch_gets_the_endpoint_s_port_and_key() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server(launcher, Duration::from_secs(10));
        let endpoint = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(
            endpoint.base_url,
            format!("http://127.0.0.1:{}/v1", spec.port)
        );
        assert_eq!(endpoint.api_key, spec.api_key);
        assert_eq!(spec.binary, PathBuf::from(HOST));
        assert_eq!(spec.model, PathBuf::from("/m/a.gguf"));
    }

    #[tokio::test]
    async fn a_server_that_ended_is_started_again_with_a_new_key() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let first = server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        alive.lock().unwrap()[0].store(false, Ordering::SeqCst);
        let second = server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert_ne!(first.api_key, second.api_key);
    }

    #[tokio::test]
    async fn another_model_replaces_the_running_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        server
            .ensure(Path::new(HOST), Path::new("/m/b.gguf"), Asker::Request)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert!(
            !alive.lock().unwrap()[0].load(Ordering::SeqCst),
            "the first was stopped"
        );
        let (_, model) = server.endpoint_and_model().await.unwrap();
        assert_eq!(model, PathBuf::from("/m/b.gguf"));
    }

    // A helper that turns up while the app runs (Dev's DANYWHERE_LLM_HOST,
    // or a download) replaces the running one.
    #[tokio::test]
    async fn another_helper_replaces_the_running_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let alive = launcher.alive.clone();
        let specs = launcher.specs.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let other = Path::new("/tmp/host/danywhere-llm-host");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        server.ensure(other, model, Asker::Request).await.unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert!(
            !alive.lock().unwrap()[0].load(Ordering::SeqCst),
            "the first helper was stopped"
        );
        assert_eq!(specs.lock().unwrap()[1].binary, other);
        // The same helper and model again: the running one.
        server.ensure(other, model, Asker::Request).await.unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_server_that_ends_while_loading_is_an_error() {
        let server = server(FakeLauncher::new(Behaviour::Exits), Duration::from_secs(10));
        let error = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap_err();
        assert!(error.contains("ended"), "{error}");
        assert!(server.endpoint_and_model().await.is_none());
        assert!(!server.is_running().await);
    }

    #[tokio::test]
    async fn a_server_that_never_answers_times_out_and_is_stopped() {
        let launcher = FakeLauncher::new(Behaviour::Hangs);
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_millis(600));
        let error = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(server.endpoint_and_model().await.is_none());
    }

    #[tokio::test]
    async fn the_server_is_ready_once_its_live_health_path_answers() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(1));
        let paths = launcher.paths.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        let asked = paths.lock().unwrap().clone();
        assert!(asked.len() >= 2, "{asked:?}");
        assert!(asked.iter().all(|path| path == "/health/live"), "{asked:?}");
    }

    #[test]
    fn a_stale_helper_is_recognised() {
        for name in [
            "/Applications/DanyWhere.app/Contents/Resources/danywhere-llm-host/danywhere-llm-host",
            "danywhere-llm-host",
            "C:\\Program Files\\DanyWhere\\danywhere-llm-host\\danywhere-llm-host.exe",
            // Linux cuts a process's name to 15 bytes.
            "danywhere-llm-h",
        ] {
            assert!(is_helper_process(name), "{name}");
        }
        for name in [
            "",
            "bash",
            "/Applications/DanyWhere.app/Contents/MacOS/danywhere",
            "danywhere",
            "/usr/bin/danywhere-llm-h",
            "danywhere-llm-host-other",
        ] {
            assert!(!is_helper_process(name), "{name}");
        }
    }

    // Phase 1 of removing llama-server (user, 2026-12-01 evening).
    #[test]
    fn a_llama_server_is_no_server_of_danywhere_s() {
        for name in [
            "llama-server",
            "/Applications/DanyWhere.app/Contents/Helpers/llama-server",
        ] {
            assert!(!is_helper_process(name), "{name}");
        }
    }

    /// A stand-in helper that writes its storage and arguments next to the
    /// storage and then reads its input until it closes.
    #[cfg(unix)]
    fn reading_helper(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("danywhere-llm-host");
        std::fs::write(
            &path,
            "#!/bin/sh\n\
             printf '%s\\n' \"$SHARPLIGHT_HOME\" \"$@\" > \"$SHARPLIGHT_HOME/../seen\"\n\
             cat > /dev/null\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[cfg(unix)]
    #[test]
    fn the_helper_keeps_its_input_open_and_gets_its_storage() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        assert_eq!(
            launcher.log_file(),
            dir.path().join("logs/danywhere-llm-host.log")
        );
        assert_eq!(
            launcher.pid_file(),
            dir.path().join("logs/danywhere-llm-host.pid")
        );
        let spec = LaunchSpec {
            binary: reading_helper(dir.path()),
            ..spec()
        };
        let mut process = launcher.launch(&spec).unwrap();
        let seen = dir.path().join("seen");
        assert!(wait_until(|| seen.exists()), "the helper ran");
        std::thread::sleep(Duration::from_millis(300));
        assert!(process.is_running(), "its input is still open");
        let lines = std::fs::read_to_string(&seen).unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines[0], dir.path().join("sharplight").to_string_lossy());
        assert!(lines.contains(&"--exit-on-stdin-eof"), "{lines:?}");
        assert!(launcher.pid_file().exists());
        assert!(launcher.log_file().exists());
        process.stop();
        assert!(!process.is_running());
        assert!(!launcher.pid_file().exists());
    }

    // A first Sharplight load takes 23-43 s, and a request may give up
    // meanwhile (the user cancels, or the warm-up's limit): the server goes
    // on loading for the next request instead of being ended with the
    // request that gave up.
    #[tokio::test]
    async fn a_start_its_request_gave_up_on_goes_on_loading() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(3));
        let launches = launcher.launches.clone();
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let gave_up = tokio::time::timeout(
            Duration::from_millis(100),
            server.ensure(Path::new(HOST), model, Asker::Request),
        )
        .await;
        assert!(gave_up.is_err(), "the request gave up while it loaded");
        let endpoint = server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 1, "the same start");
        assert!(alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(server.is_running().await);
        assert!(endpoint.base_url.starts_with("http://127.0.0.1:"));
    }

    // Befund 2 with Sharplight 0.5: a later start took 10–14 s while the
    // helper faulted the model's file in page by page; read in one go it
    // takes about 1.5 s (sidecar note 2026-12-01_0914, 2026-12-02).
    #[tokio::test]
    async fn a_start_reads_the_model_ahead_until_the_server_is_ready() {
        use crate::local_llm::read_ahead::testing::FakeReadAhead;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(2));
        let reader = FakeReadAhead::default();
        let server =
            server(launcher, Duration::from_secs(10)).with_read_ahead(Box::new(reader.clone()));
        let model = Path::new("/m/a.gguf");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert!(
            reader.until_stopped(),
            "the read stops once the server is ready"
        );
        assert_eq!(*reader.files.lock().unwrap(), vec![model.to_path_buf()]);

        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(
            reader.files.lock().unwrap().len(),
            1,
            "a running server reads nothing again"
        );
    }

    #[tokio::test]
    async fn a_start_that_fails_stops_its_read() {
        use crate::local_llm::read_ahead::testing::FakeReadAhead;
        let launcher = FakeLauncher::new(Behaviour::Exits);
        let reader = FakeReadAhead::default();
        let server =
            server(launcher, Duration::from_secs(10)).with_read_ahead(Box::new(reader.clone()));
        assert!(server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .is_err());
        assert!(reader.until_stopped());
        assert_eq!(reader.files.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_preparation_reads_the_model_ahead_too() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        use crate::local_llm::read_ahead::testing::FakeReadAhead;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let reader = FakeReadAhead::default();
        let mut preparer = crate::local_llm::prepare::testing::FakePreparer::new(Prep::EndsAfter(
            3,
            crate::local_llm::prepare::testing::success(),
        ));
        preparer.record.events = launcher.events.clone();
        let server = server(launcher, Duration::from_secs(10))
            .with_preparer(Box::new(preparer))
            .with_read_ahead(Box::new(reader.clone()));
        let run = server
            .prepare(&prepare_spec(), Duration::from_secs(1))
            .await;
        assert!(matches!(run, PrepareRun::Ran(_)), "{run:?}");
        assert!(
            reader.until_stopped(),
            "the read stops with the preparation"
        );
        assert_eq!(
            *reader.files.lock().unwrap(),
            vec![PathBuf::from("/m/a.gguf")]
        );
    }

    // The preparation and the server never run side by side (user,
    // 2026-12-01: twice 7 GB on 16 GB): a request that needs the server
    // ends the preparation first and starts the server once it has ended.
    #[tokio::test]
    async fn a_request_ends_a_running_preparation_before_its_server_starts() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let events = launcher.events.clone();
        let launches = launcher.launches.clone();
        let (server, record) = preparing_server(launcher, Prep::RunsUntilAsked);
        let preparing = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .prepare(&prepare_spec(), Duration::from_secs(5))
                    .await
            }
        });
        until_started(&record).await;
        assert_eq!(record.starts.load(Ordering::SeqCst), 1, "it started");
        let endpoint = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await;
        assert!(endpoint.is_ok(), "{endpoint:?}");
        assert_eq!(
            preparing.await.unwrap(),
            PrepareRun::Ran(RunEnd::Cancelled { forced: false })
        );
        assert_eq!(record.terminates.load(Ordering::SeqCst), 1);
        assert_eq!(launches.load(Ordering::SeqCst), 1);
        assert_eq!(
            *events.lock().unwrap(),
            vec!["preparation started", "preparation ended", "launch"]
        );
    }

    #[tokio::test]
    async fn no_preparation_starts_while_a_server_runs() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, record) = preparing_server(
            launcher,
            Prep::EndsAfter(1, crate::local_llm::prepare::testing::success()),
        );
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        assert_eq!(
            server
                .prepare(&prepare_spec(), Duration::from_secs(1))
                .await,
            PrepareRun::ServerBusy
        );
        assert_eq!(record.starts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_preparation_runs_when_no_server_does_and_frees_its_place() {
        use crate::local_llm::prepare::testing::{success, Behaviour as Prep};
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, record) = preparing_server(launcher, Prep::EndsAfter(1, success()));
        for run in 1..=2 {
            assert_eq!(
                server
                    .prepare(&prepare_spec(), Duration::from_secs(1))
                    .await,
                PrepareRun::Ran(RunEnd::Ended(success())),
                "run {run}"
            );
            assert_eq!(record.starts.load(Ordering::SeqCst), run);
        }
        assert!(!server.is_running().await, "a preparation is no server");
    }

    #[tokio::test]
    async fn only_one_preparation_runs_at_a_time() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, record) = preparing_server(launcher, Prep::RunsUntilAsked);
        let first = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .prepare(&prepare_spec(), Duration::from_secs(5))
                    .await
            }
        });
        until_started(&record).await;
        assert_eq!(
            server
                .prepare(&prepare_spec(), Duration::from_secs(1))
                .await,
            PrepareRun::AlreadyPreparing
        );
        // Deleting the model stops the server and ends the preparation.
        server.stop().await;
        assert_eq!(
            first.await.unwrap(),
            PrepareRun::Ran(RunEnd::Cancelled { forced: false })
        );
        assert_eq!(record.starts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn without_a_preparer_nothing_is_prepared() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(0)),
            Duration::from_secs(1),
        );
        assert_eq!(
            server
                .prepare(&prepare_spec(), Duration::from_secs(1))
                .await,
            PrepareRun::NoPreparer
        );
    }

    // W2 (user, 2026-12-01): a prompt the running server has read is not
    // warmed up again; two slots hold two prompts.
    #[tokio::test]
    async fn the_server_remembers_the_prompts_it_read_while_it_runs() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        assert!(!server.warmed_recently(model, 1), "no server yet");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert!(!server.warmed_recently(model, 1), "nothing read yet");
        server.note_warmed(model, 1).await;
        assert!(server.warmed_recently(model, 1));
        assert!(
            !server.warmed_recently(Path::new("/m/b.gguf"), 1),
            "another model"
        );
        server.note_warmed(model, 2).await;
        assert!(server.warmed_recently(model, 1) && server.warmed_recently(model, 2));
        server.note_warmed(model, 3).await;
        assert!(
            !server.warmed_recently(model, 1),
            "two slots: the oldest prompt is gone"
        );
        assert!(server.warmed_recently(model, 2) && server.warmed_recently(model, 3));

        // A new server has read nothing.
        server
            .ensure(Path::new(HOST), Path::new("/m/b.gguf"), Asker::Request)
            .await
            .unwrap();
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert!(!server.warmed_recently(model, 3), "a new server");
        server.note_warmed(model, 3).await;
        assert!(server.warmed_recently(model, 3));

        // One that has ended holds nothing.
        alive
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .store(false, Ordering::SeqCst);
        assert!(!server.warmed_recently(model, 3), "the server ended");
    }

    // The model's load takes about 7 GB at once, and on a Mac with 16 GB the
    // live preview's model is paged out by it. Whoever asked hears when a
    // server has read its first prompt after loading the model
    // (`LocalServer::when_loaded`), and not at the warm-ups after that.

    /// A server whose `when_loaded` counts into the returned number.
    fn server_that_tells() -> (LocalServer, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(0)),
            Duration::from_secs(10),
        );
        let told = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        server.when_loaded({
            let told = told.clone();
            move || {
                told.fetch_add(1, Ordering::SeqCst);
            }
        });
        (server, told)
    }

    #[tokio::test]
    async fn the_first_prompt_a_server_reads_tells_that_its_model_is_loaded() {
        let (server, told) = server_that_tells();
        let model = Path::new("/m/a.gguf");
        server.note_warmed(model, 1).await;
        assert_eq!(told.load(Ordering::SeqCst), 0, "no server holds the model");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(
            told.load(Ordering::SeqCst),
            0,
            "started, but its first prompt is still to be read"
        );
        server.note_warmed(model, 1).await;
        assert_eq!(told.load(Ordering::SeqCst), 1);
        // The warm-ups after it load nothing.
        server.note_warmed(model, 1).await;
        server.note_warmed(model, 2).await;
        assert_eq!(told.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_server_started_again_tells_again() {
        let (server, told) = server_that_tells();
        let model = Path::new("/m/a.gguf");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        server.note_warmed(model, 1).await;
        assert_eq!(told.load(Ordering::SeqCst), 1);
        // Another model takes its place, then this one again: a new server.
        server
            .ensure(Path::new(HOST), Path::new("/m/b.gguf"), Asker::Request)
            .await
            .unwrap();
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        assert_eq!(told.load(Ordering::SeqCst), 1);
        server.note_warmed(model, 1).await;
        assert_eq!(told.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_server_whose_helper_unloaded_the_model_tells_when_it_holds_it_again() {
        let (server, told) = server_that_tells();
        let model = Path::new("/m/a.gguf");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        let now = Instant::now();
        server.note_warmed_at(model, 1, now).await;
        assert_eq!(told.load(Ordering::SeqCst), 1);
        // A minute later the model is still held.
        server
            .note_warmed_at(model, 1, now + Duration::from_secs(60))
            .await;
        assert_eq!(told.load(Ordering::SeqCst), 1);
        // The helper unloads it `IDLE_UNLOAD` after its last request; the
        // next prompt has it loaded again.
        let later = now + Duration::from_secs(60) + IDLE_UNLOAD;
        server.note_warmed_at(model, 1, later).await;
        assert_eq!(told.load(Ordering::SeqCst), 2);
        server
            .note_warmed_at(model, 1, later + Duration::from_secs(60))
            .await;
        assert_eq!(told.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn stop_ends_the_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        server.stop().await;
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(!server.is_running().await);
    }

    // What the local model is doing, for the settings and the overlay
    // (user, 2026-12-04: the first dictation after 0.9.0 waited 32 s for
    // the first load without a hint).

    use crate::local_llm::activity::follow;

    /// What the server shows about `/m/a.gguf`, the model of these tests:
    /// no model while idle.
    fn shown(activity: LocalModelActivity, request_waits: bool) -> Shown {
        Shown {
            model: (activity != LocalModelActivity::Idle).then(|| PathBuf::from("/m/a.gguf")),
            activity,
            request_waits,
        }
    }

    /// What `server` shows from now on, as the app sends it.
    async fn record(server: &LocalServer) -> std::sync::Arc<std::sync::Mutex<Vec<Shown>>> {
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        tokio::spawn({
            let sent = sent.clone();
            follow(server.subscribe(), move |shown| {
                sent.lock().unwrap().push(shown)
            })
        });
        settle().await;
        sent
    }

    /// Lets the follower see the last change.
    async fn settle() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    fn sent(record: &std::sync::Mutex<Vec<Shown>>) -> Vec<Shown> {
        record.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn a_request_s_start_goes_from_idle_through_loading_to_ready() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(2)),
            Duration::from_secs(10),
        );
        assert_eq!(
            server.activity_at(Instant::now()).activity,
            LocalModelActivity::Idle
        );
        let record = record(&server).await;
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        settle().await;
        assert_eq!(
            sent(&record),
            vec![
                shown(LocalModelActivity::Idle, false),
                shown(LocalModelActivity::Loading, true),
                shown(LocalModelActivity::Ready, false),
            ]
        );
        assert_eq!(
            server.activity_at(Instant::now()).activity,
            LocalModelActivity::Ready
        );
    }

    #[tokio::test]
    async fn a_request_to_the_running_server_makes_nobody_wait() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(0)),
            Duration::from_secs(10),
        );
        let model = Path::new("/m/a.gguf");
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        let record = record(&server).await;
        for _ in 0..3 {
            server
                .ensure(Path::new(HOST), model, Asker::Request)
                .await
                .unwrap();
            settle().await;
        }
        assert_eq!(sent(&record), vec![shown(LocalModelActivity::Ready, false)]);
    }

    #[tokio::test]
    async fn a_server_that_ends_while_loading_has_failed_with_its_reason() {
        let server = server(FakeLauncher::new(Behaviour::Exits), Duration::from_secs(10));
        let record = record(&server).await;
        let error = server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap_err();
        settle().await;
        let failed = LocalModelActivity::Failed { reason: error };
        assert_eq!(sent(&record).last(), Some(&shown(failed.clone(), false)));
        assert!(
            !sent(&record)
                .iter()
                .any(|shown| shown.activity == LocalModelActivity::Ready),
            "{:?}",
            sent(&record)
        );
        assert_eq!(server.activity_at(Instant::now()).activity, failed);
    }

    #[tokio::test]
    async fn a_stopped_server_is_idle() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(0)),
            Duration::from_secs(10),
        );
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        let record = record(&server).await;
        server.stop().await;
        settle().await;
        assert_eq!(
            sent(&record),
            vec![
                shown(LocalModelActivity::Ready, false),
                shown(LocalModelActivity::Idle, false),
            ]
        );
        assert_eq!(
            server.activity_at(Instant::now()).activity,
            LocalModelActivity::Idle
        );
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        server.stop_now();
        assert_eq!(
            server.activity_at(Instant::now()).activity,
            LocalModelActivity::Idle
        );
    }

    // The helper unloads the model after its idle time by itself, and a
    // helper that ended holds nothing: the next request loads it again.
    #[tokio::test]
    async fn the_model_is_idle_once_the_helper_unloaded_it_or_ended() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        let now = Instant::now();
        assert_eq!(server.activity_at(now).activity, LocalModelActivity::Ready);
        assert_eq!(
            server
                .activity_at(now + Duration::from_secs(31 * 60))
                .activity,
            LocalModelActivity::Idle
        );
        alive.lock().unwrap()[0].store(false, Ordering::SeqCst);
        assert_eq!(server.activity_at(now).activity, LocalModelActivity::Idle);
    }

    #[tokio::test]
    async fn a_preparation_shows_preparing_then_idle() {
        use crate::local_llm::prepare::testing::{success, Behaviour as Prep};
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, _record) = preparing_server(launcher, Prep::EndsAfter(3, success()));
        let record = record(&server).await;
        let run = server
            .prepare(&prepare_spec(), Duration::from_secs(1))
            .await;
        assert_eq!(run, PrepareRun::Ran(RunEnd::Ended(success())));
        settle().await;
        assert_eq!(
            sent(&record),
            vec![
                shown(LocalModelActivity::Idle, false),
                shown(LocalModelActivity::Preparing, false),
                shown(LocalModelActivity::Idle, false),
            ]
        );
    }

    #[tokio::test]
    async fn a_failed_preparation_says_why() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let failed = crate::local_llm::prepare::Ended {
            code: Some(4),
            stdout: "{\"ok\":false,\"error\":\"does_not_fit\",\"message\":\"needs 9 GB\"}\n"
                .to_string(),
        };
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let (server, _record) = preparing_server(launcher, Prep::EndsAfter(1, failed));
        server
            .prepare(&prepare_spec(), Duration::from_secs(1))
            .await;
        assert_eq!(
            server.activity_at(Instant::now()).activity,
            LocalModelActivity::Failed {
                reason: "does_not_fit: needs 9 GB".to_string()
            }
        );
    }

    // A request during the preparation ends it and starts its server: it
    // waits all along, and the model never shows idle in between.
    #[tokio::test]
    async fn a_request_waits_for_the_preparation_it_ends_and_the_load() {
        use crate::local_llm::prepare::testing::Behaviour as Prep;
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(2));
        let (server, prep) = preparing_server(launcher, Prep::RunsUntilAsked);
        let record = record(&server).await;
        let preparing = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .prepare(&prepare_spec(), Duration::from_secs(5))
                    .await
            }
        });
        until_started(&prep).await;
        settle().await;
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request)
            .await
            .unwrap();
        preparing.await.unwrap();
        settle().await;
        let sent = sent(&record);
        assert_eq!(
            sent.first(),
            Some(&shown(LocalModelActivity::Idle, false)),
            "{sent:?}"
        );
        assert_eq!(
            sent.get(1),
            Some(&shown(LocalModelActivity::Preparing, false)),
            "{sent:?}"
        );
        assert_eq!(
            sent.last(),
            Some(&shown(LocalModelActivity::Ready, false)),
            "{sent:?}"
        );
        let between = &sent[2..sent.len() - 1];
        assert!(
            !between.is_empty()
                && between.iter().all(|shown| shown.request_waits
                    && matches!(
                        shown.activity,
                        LocalModelActivity::Preparing | LocalModelActivity::Loading
                    )),
            "{sent:?}"
        );
        assert!(
            between
                .iter()
                .any(|shown| shown.activity == LocalModelActivity::Loading),
            "{sent:?}"
        );
    }

    // The warm-up at a recording's start loads the model ahead; nobody
    // waits for its answer.
    #[tokio::test]
    async fn a_warm_up_alone_makes_no_request_wait() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(2)),
            Duration::from_secs(10),
        );
        let record = record(&server).await;
        server
            .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::WarmUp)
            .await
            .unwrap();
        settle().await;
        assert_eq!(
            sent(&record),
            vec![
                shown(LocalModelActivity::Idle, false),
                shown(LocalModelActivity::Loading, false),
                shown(LocalModelActivity::Ready, false),
            ]
        );
    }

    // The dictation's request waits for the start its warm-up began.
    #[tokio::test]
    async fn a_request_during_a_warm_up_s_load_waits_for_it() {
        let server = std::sync::Arc::new(server(
            FakeLauncher::new(Behaviour::LoadsAfter(4)),
            Duration::from_secs(10),
        ));
        let model = Path::new("/m/a.gguf");
        let record = record(&server).await;
        let warming = tokio::spawn({
            let server = server.clone();
            async move {
                server
                    .ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::WarmUp)
                    .await
            }
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        server
            .ensure(Path::new(HOST), model, Asker::Request)
            .await
            .unwrap();
        warming.await.unwrap().unwrap();
        settle().await;
        assert_eq!(
            sent(&record),
            vec![
                shown(LocalModelActivity::Idle, false),
                shown(LocalModelActivity::Loading, false),
                shown(LocalModelActivity::Loading, true),
                shown(LocalModelActivity::Ready, false),
            ]
        );
    }

    // A request that gives up while it waits (cancelled) waits no more.
    #[tokio::test]
    async fn a_request_that_gives_up_waits_no_more() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(5)),
            Duration::from_secs(10),
        );
        let record = record(&server).await;
        let gave_up = tokio::time::timeout(
            Duration::from_millis(300),
            server.ensure(Path::new(HOST), Path::new("/m/a.gguf"), Asker::Request),
        )
        .await;
        assert!(gave_up.is_err());
        settle().await;
        assert_eq!(
            sent(&record).last(),
            Some(&shown(LocalModelActivity::Loading, false)),
            "{:?}",
            sent(&record)
        );
    }

    #[tokio::test]
    async fn the_activity_names_the_model_the_server_runs() {
        let server = server(
            FakeLauncher::new(Behaviour::LoadsAfter(0)),
            Duration::from_secs(10),
        );
        for model in ["/m/a.gguf", "/m/b.gguf"] {
            server
                .ensure(Path::new(HOST), Path::new(model), Asker::Request)
                .await
                .unwrap();
            assert_eq!(
                server.activity_at(Instant::now()).model,
                Some(PathBuf::from(model))
            );
        }
    }
}

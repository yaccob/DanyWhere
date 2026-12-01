//! DanyWhere: the server process that runs the local model, llama-server or
//! the Sharplight helper ([`LocalEngine`]).
//!
//! DanyWhere starts it when a request first needs it, on `127.0.0.1` with a
//! free port and a key of its own for each start, waits until it answers
//! its health path, and keeps it for every request after that. It stops it
//! when another model or engine is wanted and when DanyWhere quits. The
//! server itself unloads the model after [`IDLE_UNLOAD`] without requests
//! and loads it again with the next one; the warm-up at the start of a
//! recording (`model_warmup`) makes that fall into the speaking time.

use super::engine::LocalEngine;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Context for frame, prompts, context block, dictation and answer: the
/// user's own prompt is about 1300 tokens, a full context block about 1300.
pub const CONTEXT_TOKENS: u32 = 8192;

/// The longest answer: a local model can run away and write until the
/// request times out (Ministral 3 14B did, three times in 24 requests).
pub const MAX_ANSWER_TOKENS: u32 = 2048;

/// The server unloads the model after this long without a request.
pub const IDLE_UNLOAD: Duration = Duration::from_secs(30 * 60);

/// How long loading may take before the start counts as failed: a model
/// read from a slow disk for the first time.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(180);

/// Sharplight's slots: with one it almost never reused the cached start of
/// the prompt, with two 11 of 12 requests did (sidecar note
/// `2026-12-01_0914_sharplight-einbinden`, finding 1).
pub const SHARPLIGHT_SLOTS: u32 = 2;

/// The variable that gives the Sharplight helper its storage. Without it,
/// Sharplight follows the `storage.json` of an installed Sharplight Studio.
pub const SHARPLIGHT_HOME_VAR: &str = "SHARPLIGHT_HOME";

/// How to start one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub engine: LocalEngine,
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

/// The server's arguments for `spec`, by its engine.
pub fn arguments(spec: &LaunchSpec) -> Vec<String> {
    match spec.engine {
        LocalEngine::LlamaServer => llama_server_arguments(spec),
        LocalEngine::Sharplight => sharplight_arguments(spec),
    }
}

/// llama-server's arguments for `spec`: only this computer can reach it,
/// one slot (so the one prompt stays in its cache), the context, flash
/// attention, the KV cache in 8 bits, no reasoning, no web UI, no network.
fn llama_server_arguments(spec: &LaunchSpec) -> Vec<String> {
    let mut args: Vec<String> = vec!["-m".into(), spec.model.to_string_lossy().into_owned()];
    for (flag, value) in [
        ("--host", "127.0.0.1".to_string()),
        ("--port", spec.port.to_string()),
        ("--api-key", spec.api_key.clone()),
        ("-c", CONTEXT_TOKENS.to_string()),
        ("-np", "1".to_string()),
        ("-fa", "on".to_string()),
        ("-ctk", "q8_0".to_string()),
        ("-ctv", "q8_0".to_string()),
        ("--reasoning", "off".to_string()),
        ("-n", MAX_ANSWER_TOKENS.to_string()),
        ("--sleep-idle-seconds", IDLE_UNLOAD.as_secs().to_string()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args.push("--no-webui".to_string());
    args.push("--offline".to_string());
    args
}

/// The Sharplight helper's arguments for `spec` (the helper's contract,
/// sidecar note `2026-12-01_0914_sharplight-einbinden`): only this computer
/// can reach it, with a key; the context, two slots, the KV cache in
/// 8 bits; it unloads the model after [`IDLE_UNLOAD`] and ends when its
/// standard input closes.
fn sharplight_arguments(spec: &LaunchSpec) -> Vec<String> {
    let mut args = Vec::new();
    for (flag, value) in [
        ("--model", spec.model.to_string_lossy().into_owned()),
        ("--listen", format!("http://127.0.0.1:{}", spec.port)),
        ("--api-key", spec.api_key.clone()),
        ("--ctx", CONTEXT_TOKENS.to_string()),
        ("--slots", SHARPLIGHT_SLOTS.to_string()),
        ("--kv-tokens", CONTEXT_TOKENS.to_string()),
        ("--kv-type", "q8_0".to_string()),
        ("--idle-timeout", IDLE_UNLOAD.as_secs().to_string()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args.push("--exit-on-stdin-eof".to_string());
    args
}

/// The variables the server of `engine` is started with: Sharplight gets
/// its own storage `sharplight_home` ([`SHARPLIGHT_HOME_VAR`]).
pub fn environment(engine: LocalEngine, sharplight_home: &Path) -> Vec<(&'static str, PathBuf)> {
    match engine {
        LocalEngine::LlamaServer => Vec::new(),
        LocalEngine::Sharplight => vec![(SHARPLIGHT_HOME_VAR, sharplight_home.to_path_buf())],
    }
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

/// How often `/health` is asked while the model loads.
const HEALTH_POLL: Duration = Duration::from_millis(200);

/// Waits until the server at `port` answers `path` with 200; 503 means
/// it is still loading. Fails when `process` ends or `timeout` passes.
async fn wait_healthy(
    port: u16,
    path: &str,
    process: &mut dyn Process,
    timeout: Duration,
) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}{path}");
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

/// Starts the real server of a launch's engine, its output into
/// `<log_dir>/<helper>.log` (the last start only).
pub struct ProcessLauncher {
    pub log_dir: PathBuf,
    /// Sharplight's own storage ([`SHARPLIGHT_HOME_VAR`]).
    pub sharplight_home: PathBuf,
}

impl ProcessLauncher {
    /// The log of `engine`'s server.
    pub fn log_file(&self, engine: LocalEngine) -> PathBuf {
        self.log_dir.join(format!("{}.log", engine.helper_name()))
    }

    /// Holds the process id of `engine`'s server while it runs, so a
    /// DanyWhere that crashed can end it at the next start ([`end_stale`]).
    pub fn pid_file(&self, engine: LocalEngine) -> PathBuf {
        self.log_dir.join(format!("{}.pid", engine.helper_name()))
    }
}

impl Launcher for ProcessLauncher {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
        std::fs::create_dir_all(&self.log_dir)?;
        let log = std::fs::File::create(self.log_file(spec.engine))?;
        let mut command = std::process::Command::new(&spec.binary);
        command
            .args(arguments(spec))
            .stdout(log.try_clone()?)
            .stderr(log);
        for (name, value) in environment(spec.engine, &self.sharplight_home) {
            std::fs::create_dir_all(&value)?;
            command.env(name, value);
        }
        // Sharplight ends when its input closes: the pipe stays open as
        // long as the child is held, and closes with DanyWhere.
        command.stdin(if spec.engine.ends_with_stdin() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for a helper of a windowed app.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn()?;
        let pid_file = self.pid_file(spec.engine);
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

/// Whether `name`, a process's name as `ps -o comm=` gives it, is a server
/// of one of the engines: macOS gives the executable's path, Linux its
/// file name cut to 15 bytes.
pub fn is_engine_process(name: &str) -> bool {
    /// Linux's limit on a process's name (`TASK_COMM_LEN` - 1).
    const LINUX_NAME_BYTES: usize = 15;
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let file = file.strip_suffix(".exe").unwrap_or(file);
    [LocalEngine::LlamaServer, LocalEngine::Sharplight]
        .iter()
        .any(|engine| {
            let helper = engine.helper_name();
            file == helper
                // A cut name is a bare one: Linux gives no path.
                || (name == file
                    && file.len() == LINUX_NAME_BYTES
                    && helper.len() > LINUX_NAME_BYTES
                    && helper.starts_with(file))
        })
}

/// Ends a server that a DanyWhere before this one started and left
/// running (it crashed or was killed): the process in `pid_file`, if it is
/// still a server of an engine ([`is_engine_process`]).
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
        if is_engine_process(&name) {
            log::info!("Ending the local model's server {pid} left from before");
            // SAFETY: kill(2) with a process id read from our own file; it
            // only sends a signal.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    // Elsewhere (Windows) the Sharplight helper ends with its input; a
    // llama-server never runs there.
    #[cfg(not(unix))]
    let _ = pid;
}

/// Starts a server of `engine` and waits until it answers its health path;
/// stops it when it doesn't within `health_timeout`.
async fn start(
    launcher: &dyn Launcher,
    engine: LocalEngine,
    binary: &Path,
    model: &Path,
    health_timeout: Duration,
) -> Result<Running, String> {
    let spec = LaunchSpec {
        engine,
        binary: binary.to_path_buf(),
        model: model.to_path_buf(),
        port: free_port().map_err(|error| format!("No free port: {error}"))?,
        api_key: new_api_key()?,
    };
    log::info!(
        "Starting the local model's server ({:?}) on port {} with {}",
        engine,
        spec.port,
        model.display()
    );
    let started = std::time::Instant::now();
    let mut process = launcher
        .launch(&spec)
        .map_err(|error| format!("The local model's server did not start: {error}"))?;
    if let Err(error) = wait_healthy(
        spec.port,
        engine.health_path(),
        process.as_mut(),
        health_timeout,
    )
    .await
    {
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
        engine,
        binary: binary.to_path_buf(),
        model: model.to_path_buf(),
    })
}

struct Running {
    process: Box<dyn Process>,
    endpoint: Endpoint,
    engine: LocalEngine,
    binary: PathBuf,
    model: PathBuf,
}

/// The one local server.
pub struct LocalServer {
    launcher: std::sync::Arc<dyn Launcher>,
    running: std::sync::Arc<tokio::sync::Mutex<Option<Running>>>,
    health_timeout: Duration,
}

impl LocalServer {
    pub fn new(launcher: Box<dyn Launcher>, health_timeout: Duration) -> Self {
        Self {
            launcher: std::sync::Arc::from(launcher),
            running: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            health_timeout,
        }
    }

    /// The endpoint of a server of `engine` running `model` with `binary`:
    /// the running one, or a new one once it answers its health path. A
    /// server that has ended or runs another model or engine is replaced.
    ///
    /// A start runs as a task of its own: when the request that started it
    /// gives up (cancelled, or the warm-up's limit), the server goes on
    /// loading, and the next request finds it. The post-processing time
    /// limit doesn't count the start (`llm_timeouts::within_limit_once_ready`);
    /// the start is bounded by `health_timeout`.
    pub async fn ensure(
        &self,
        engine: LocalEngine,
        binary: &Path,
        model: &Path,
    ) -> Result<Endpoint, String> {
        let mut running = self.running.clone().lock_owned().await;
        if let Some(current) = running.as_mut() {
            if current.engine == engine
                && current.binary == binary
                && current.model == model
                && current.process.is_running()
            {
                return Ok(current.endpoint.clone());
            }
        }
        if let Some(mut old) = running.take() {
            old.process.stop();
        }
        let launcher = self.launcher.clone();
        let health_timeout = self.health_timeout;
        let (binary, model) = (binary.to_path_buf(), model.to_path_buf());
        tokio::spawn(async move {
            let started = start(launcher.as_ref(), engine, &binary, &model, health_timeout).await?;
            let endpoint = started.endpoint.clone();
            *running = Some(started);
            Ok(endpoint)
        })
        .await
        .map_err(|error| format!("The local model's server did not start: {error}"))?
    }

    /// Stops the server, if one runs.
    pub async fn stop(&self) {
        if let Some(mut running) = self.running.lock().await.take() {
            running.process.stop();
        }
    }

    /// Stops the server without waiting for a request that holds it (on quit).
    pub fn stop_now(&self) {
        if let Ok(mut running) = self.running.try_lock() {
            if let Some(mut running) = running.take() {
                running.process.stop();
            }
        }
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

    /// The engine of the running server, if one runs.
    pub async fn running_engine(&self) -> Option<LocalEngine> {
        let mut running = self.running.lock().await;
        let running = running.as_mut()?;
        running.process.is_running().then_some(running.engine)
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

/// A stand-in for a server: answers any path on the launch's port and keeps
/// the paths it was asked for.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// How the stand-in behaves after a launch.
    #[derive(Clone, Copy)]
    pub(crate) enum Behaviour {
        /// `/health` answers 503 this many times, then 200.
        LoadsAfter(usize),
        /// The process ends before it answers.
        Exits,
        /// It runs but never answers.
        Hangs,
    }

    pub(crate) struct FakeProcess {
        alive: Arc<AtomicBool>,
        task: Option<tokio::task::JoinHandle<()>>,
    }

    impl Process for FakeProcess {
        fn is_running(&mut self) -> bool {
            self.alive.load(Ordering::SeqCst)
        }
        fn stop(&mut self) {
            self.alive.store(false, Ordering::SeqCst);
            if let Some(task) = self.task.take() {
                task.abort();
            }
        }
    }

    pub(crate) struct FakeLauncher {
        behaviour: Behaviour,
        pub(crate) launches: Arc<AtomicUsize>,
        pub(crate) specs: Arc<Mutex<Vec<LaunchSpec>>>,
        pub(crate) alive: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
        /// The paths the servers were asked for, in order.
        pub(crate) paths: Arc<Mutex<Vec<String>>>,
    }

    impl FakeLauncher {
        pub(crate) fn new(behaviour: Behaviour) -> Self {
            Self {
                behaviour,
                launches: Arc::new(AtomicUsize::new(0)),
                specs: Arc::new(Mutex::new(Vec::new())),
                alive: Arc::new(Mutex::new(Vec::new())),
                paths: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    async fn serve_health(
        listener: TcpListener,
        mut unavailable: usize,
        paths: Arc<Mutex<Vec<String>>>,
    ) {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0u8; 1024];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            if let Some(path) = request.split_whitespace().nth(1) {
                paths.lock().unwrap().push(path.to_string());
            }
            let response = if unavailable > 0 {
                unavailable -= 1;
                "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            } else {
                "HTTP/1.1 200 OK\r\ncontent-length: 15\r\nconnection: close\r\n\r\n{\"status\":\"ok\"}"
            };
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    }

    impl Launcher for FakeLauncher {
        fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
            self.launches.fetch_add(1, Ordering::SeqCst);
            self.specs.lock().unwrap().push(spec.clone());
            let alive = Arc::new(AtomicBool::new(true));
            self.alive.lock().unwrap().push(alive.clone());
            let task = match self.behaviour {
                Behaviour::LoadsAfter(unavailable) => {
                    let std_listener = std::net::TcpListener::bind(("127.0.0.1", spec.port))?;
                    std_listener.set_nonblocking(true)?;
                    let listener = TcpListener::from_std(std_listener)?;
                    Some(tokio::spawn(serve_health(
                        listener,
                        unavailable,
                        self.paths.clone(),
                    )))
                }
                Behaviour::Exits => {
                    alive.store(false, Ordering::SeqCst);
                    None
                }
                Behaviour::Hangs => None,
            };
            Ok(Box::new(FakeProcess { alive, task }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::sync::atomic::Ordering;

    fn spec() -> LaunchSpec {
        LaunchSpec {
            engine: LocalEngine::LlamaServer,
            binary: PathBuf::from("/Applications/DanyWhere.app/Contents/Helpers/llama-server"),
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
        assert_eq!(value_after(&args, "--host"), Some("127.0.0.1"));
        assert_eq!(value_after(&args, "--port"), Some("54321"));
        assert_eq!(value_after(&args, "--api-key"), Some("k3y"));
        assert!(args.iter().any(|arg| arg == "--offline"));
        assert!(args.iter().any(|arg| arg == "--no-webui"));
        assert!(!args.iter().any(|arg| arg.contains("0.0.0.0")));
    }

    #[test]
    fn the_server_runs_the_model_as_measured() {
        let args = arguments(&spec());
        assert_eq!(
            value_after(&args, "-m"),
            Some("/Users/a/Library/Application Support/x/models/llm/m.gguf")
        );
        assert_eq!(value_after(&args, "-c"), Some("8192"));
        assert_eq!(value_after(&args, "-np"), Some("1"));
        assert_eq!(value_after(&args, "-fa"), Some("on"));
        assert_eq!(value_after(&args, "-ctk"), Some("q8_0"));
        assert_eq!(value_after(&args, "-ctv"), Some("q8_0"));
        assert_eq!(value_after(&args, "--reasoning"), Some("off"));
        assert_eq!(value_after(&args, "-n"), Some("2048"));
        assert_eq!(value_after(&args, "--sleep-idle-seconds"), Some("1800"));
    }

    fn server(launcher: FakeLauncher, timeout: Duration) -> LocalServer {
        LocalServer::new(Box::new(launcher), timeout)
    }

    const BINARY: &str = "/Applications/DanyWhere.app/Contents/Helpers/llama-server";
    const LLAMA: LocalEngine = LocalEngine::LlamaServer;
    const SHARPLIGHT: LocalEngine = LocalEngine::Sharplight;
    const HOST: &str =
        "/Applications/DanyWhere.app/Contents/Helpers/danywhere-llm-host/danywhere-llm-host";

    #[tokio::test]
    async fn a_started_server_is_used_again() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let first = server
            .ensure(LLAMA, Path::new(BINARY), model)
            .await
            .unwrap();
        let second = server
            .ensure(LLAMA, Path::new(BINARY), model)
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
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await;
        assert!(endpoint.is_ok(), "{endpoint:?}");
    }

    #[tokio::test]
    async fn the_launch_gets_the_endpoint_s_port_and_key() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server(launcher, Duration::from_secs(10));
        let endpoint = server
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        let spec = specs.lock().unwrap()[0].clone();
        assert_eq!(
            endpoint.base_url,
            format!("http://127.0.0.1:{}/v1", spec.port)
        );
        assert_eq!(endpoint.api_key, spec.api_key);
        assert_eq!(spec.binary, PathBuf::from(BINARY));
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
            .ensure(LLAMA, Path::new(BINARY), model)
            .await
            .unwrap();
        alive.lock().unwrap()[0].store(false, Ordering::SeqCst);
        let second = server
            .ensure(LLAMA, Path::new(BINARY), model)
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
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        server
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/b.gguf"))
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

    #[tokio::test]
    async fn a_server_that_ends_while_loading_is_an_error() {
        let server = server(FakeLauncher::new(Behaviour::Exits), Duration::from_secs(10));
        let error = server
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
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
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(server.endpoint_and_model().await.is_none());
    }

    fn sharplight_spec() -> LaunchSpec {
        LaunchSpec {
            engine: SHARPLIGHT,
            binary: PathBuf::from(HOST),
            ..spec()
        }
    }

    #[test]
    fn sharplight_is_started_as_the_helper_s_contract_says() {
        let args = arguments(&sharplight_spec());
        assert_eq!(
            value_after(&args, "--model"),
            Some("/Users/a/Library/Application Support/x/models/llm/m.gguf")
        );
        assert_eq!(
            value_after(&args, "--listen"),
            Some("http://127.0.0.1:54321")
        );
        assert_eq!(value_after(&args, "--api-key"), Some("k3y"));
        assert_eq!(value_after(&args, "--ctx"), Some("8192"));
        assert_eq!(value_after(&args, "--slots"), Some("2"));
        assert_eq!(value_after(&args, "--kv-tokens"), Some("8192"));
        assert_eq!(value_after(&args, "--kv-type"), Some("q8_0"));
        assert_eq!(value_after(&args, "--idle-timeout"), Some("1800"));
        assert_eq!(args.last().map(String::as_str), Some("--exit-on-stdin-eof"));
        // None of llama-server's flags.
        for flag in ["-m", "-np", "--host", "--port", "--offline", "-c"] {
            assert!(!args.iter().any(|arg| arg == flag), "{flag}");
        }
        assert!(!args.iter().any(|arg| arg.contains("0.0.0.0")));
    }

    #[test]
    fn only_sharplight_gets_storage_of_its_own() {
        let home = Path::new("/data/com.yaccob.danywhere/sharplight");
        assert_eq!(
            environment(SHARPLIGHT, home),
            vec![("SHARPLIGHT_HOME", home.to_path_buf())]
        );
        assert!(environment(LLAMA, home).is_empty());
    }

    #[tokio::test]
    async fn each_engine_is_ready_on_its_own_health_path() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(1));
        let paths = launcher.paths.clone();
        let specs = launcher.specs.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(SHARPLIGHT, Path::new(HOST), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        assert_eq!(specs.lock().unwrap()[0].engine, SHARPLIGHT);
        assert_eq!(specs.lock().unwrap()[0].binary, PathBuf::from(HOST));
        let asked = paths.lock().unwrap().clone();
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|path| path == "/health/live"), "{asked:?}");
        server.stop().await;

        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(1));
        let paths = launcher.paths.clone();
        let server = self::server(launcher, Duration::from_secs(10));
        server
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        let asked = paths.lock().unwrap().clone();
        assert!(asked.iter().all(|path| path == "/health"), "{asked:?}");
    }

    #[tokio::test]
    async fn another_engine_replaces_the_running_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        server
            .ensure(LLAMA, Path::new(BINARY), model)
            .await
            .unwrap();
        assert_eq!(server.running_engine().await, Some(LLAMA));
        server
            .ensure(SHARPLIGHT, Path::new(HOST), model)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert!(
            !alive.lock().unwrap()[0].load(Ordering::SeqCst),
            "llama-server was stopped"
        );
        assert_eq!(server.running_engine().await, Some(SHARPLIGHT));
        // The same engine and model again: the running one.
        server
            .ensure(SHARPLIGHT, Path::new(HOST), model)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_stale_server_of_either_engine_is_recognised() {
        for name in [
            "/Applications/DanyWhere.app/Contents/Helpers/llama-server",
            "/Applications/DanyWhere.app/Contents/Helpers/danywhere-llm-host/danywhere-llm-host",
            "danywhere-llm-host",
            // Linux cuts a process's name to 15 bytes.
            "danywhere-llm-h",
            "llama-server",
        ] {
            assert!(is_engine_process(name), "{name}");
        }
        for name in [
            "",
            "bash",
            "/Applications/DanyWhere.app/Contents/MacOS/danywhere",
            "danywhere",
            "/usr/bin/danywhere-llm-h",
            "llama-server-other",
        ] {
            assert!(!is_engine_process(name), "{name}");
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
    fn the_sharplight_helper_keeps_its_input_open_and_gets_its_storage() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let spec = LaunchSpec {
            binary: reading_helper(dir.path()),
            ..sharplight_spec()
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
        assert!(launcher.pid_file(SHARPLIGHT).exists());
        assert!(launcher.log_file(SHARPLIGHT).exists());
        process.stop();
        assert!(!process.is_running());
        assert!(!launcher.pid_file(SHARPLIGHT).exists());
    }

    #[cfg(unix)]
    #[test]
    fn llama_server_gets_no_input_and_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        assert_eq!(
            launcher.log_file(LLAMA),
            dir.path().join("logs/llama-server.log")
        );
        assert_eq!(
            launcher.pid_file(SHARPLIGHT),
            dir.path().join("logs/danywhere-llm-host.pid")
        );
        let spec = LaunchSpec {
            binary: reading_helper(dir.path()),
            ..self::spec()
        };
        let mut process = launcher.launch(&spec).unwrap();
        assert!(
            wait_until(|| !process.is_running()),
            "with no input the stand-in ends at once"
        );
        assert!(!dir.path().join("sharplight").exists());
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
            server.ensure(SHARPLIGHT, Path::new(HOST), model),
        )
        .await;
        assert!(gave_up.is_err(), "the request gave up while it loaded");
        let endpoint = server
            .ensure(SHARPLIGHT, Path::new(HOST), model)
            .await
            .unwrap();
        assert_eq!(launches.load(Ordering::SeqCst), 1, "the same start");
        assert!(alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert_eq!(server.running_engine().await, Some(SHARPLIGHT));
        assert!(endpoint.base_url.starts_with("http://127.0.0.1:"));
    }

    #[tokio::test]
    async fn stop_ends_the_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(LLAMA, Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        server.stop().await;
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(!server.is_running().await);
    }
}

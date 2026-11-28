//! DanyWhere: the llama-server process that runs the local model.
//!
//! DanyWhere starts it when a request first needs it, on `127.0.0.1` with a
//! free port and a key of its own for each start, waits until it answers
//! `/health`, and keeps it for every request after that. It stops it when
//! another model is wanted and when DanyWhere quits. The server itself
//! unloads the model after [`IDLE_UNLOAD`] without requests and loads it
//! again with the next one; the warm-up at the start of a recording
//! (`model_warmup`) makes that fall into the speaking time.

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

/// llama-server's arguments for `spec`: only this computer can reach it,
/// one slot (so the one prompt stays in its cache), the context, flash
/// attention, the KV cache in 8 bits, no reasoning, no web UI, no network.
pub fn arguments(spec: &LaunchSpec) -> Vec<String> {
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

/// Waits until the server at `port` answers `/health` with 200; 503 means
/// it is still loading. Fails when `process` ends or `timeout` passes.
async fn wait_healthy(
    port: u16,
    process: &mut dyn Process,
    timeout: Duration,
) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}/health");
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

/// Starts the real llama-server, its output into `log` (the last start only).
pub struct ProcessLauncher {
    pub log: PathBuf,
    /// Holds the process id while it runs, so a DanyWhere that crashed can
    /// end it at the next start ([`end_stale`]).
    pub pid_file: PathBuf,
}

impl Launcher for ProcessLauncher {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
        if let Some(dir) = self.log.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log = std::fs::File::create(&self.log)?;
        let child = std::process::Command::new(&spec.binary)
            .args(arguments(spec))
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        let _ = std::fs::write(&self.pid_file, child.id().to_string());
        Ok(Box::new(ChildProcess {
            child,
            pid_file: self.pid_file.clone(),
        }))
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

/// Ends a llama-server that a DanyWhere before this one started and left
/// running (it crashed or was killed): the process in `pid_file`, if it is
/// still a llama-server.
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
        if name.ends_with("llama-server") {
            log::info!("Ending the local model's server {pid} left from before");
            // SAFETY: kill(2) with a process id read from our own file; it
            // only sends a signal.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
}

struct Running {
    process: Box<dyn Process>,
    endpoint: Endpoint,
    model: PathBuf,
}

/// The one local server.
pub struct LocalServer {
    launcher: Box<dyn Launcher>,
    running: tokio::sync::Mutex<Option<Running>>,
    health_timeout: Duration,
}

impl LocalServer {
    pub fn new(launcher: Box<dyn Launcher>, health_timeout: Duration) -> Self {
        Self {
            launcher,
            running: tokio::sync::Mutex::new(None),
            health_timeout,
        }
    }

    /// The endpoint of a server running `model` with `binary`: the running
    /// one, or a new one once it answers `/health`. A server that has ended
    /// or runs another model is replaced.
    pub async fn ensure(&self, binary: &Path, model: &Path) -> Result<Endpoint, String> {
        let mut running = self.running.lock().await;
        if let Some(current) = running.as_mut() {
            if current.model == model && current.process.is_running() {
                return Ok(current.endpoint.clone());
            }
        }
        if let Some(mut old) = running.take() {
            old.process.stop();
        }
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
        let mut process = self
            .launcher
            .launch(&spec)
            .map_err(|error| format!("The local model's server did not start: {error}"))?;
        if let Err(error) = wait_healthy(spec.port, process.as_mut(), self.health_timeout).await {
            process.stop();
            return Err(error);
        }
        log::info!(
            "The local model's server is ready after {:?}",
            started.elapsed()
        );
        let endpoint = Endpoint {
            base_url: format!("http://127.0.0.1:{}/v1", spec.port),
            api_key: spec.api_key,
        };
        *running = Some(Running {
            process,
            endpoint: endpoint.clone(),
            model: model.to_path_buf(),
        });
        Ok(endpoint)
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

    #[cfg(test)]
    async fn endpoint_and_model(&self) -> Option<(Endpoint, PathBuf)> {
        self.running
            .lock()
            .await
            .as_ref()
            .map(|running| (running.endpoint.clone(), running.model.clone()))
    }
}

/// A stand-in for llama-server: answers `/health` on the launch's port.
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
    }

    impl FakeLauncher {
        pub(crate) fn new(behaviour: Behaviour) -> Self {
            Self {
                behaviour,
                launches: Arc::new(AtomicUsize::new(0)),
                specs: Arc::new(Mutex::new(Vec::new())),
                alive: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    async fn serve_health(listener: TcpListener, mut unavailable: usize) {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer).await;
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
                    Some(tokio::spawn(serve_health(listener, unavailable)))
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

    #[tokio::test]
    async fn a_started_server_is_used_again() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let launches = launcher.launches.clone();
        let server = server(launcher, Duration::from_secs(10));
        let model = Path::new("/m/a.gguf");
        let first = server.ensure(Path::new(BINARY), model).await.unwrap();
        let second = server.ensure(Path::new(BINARY), model).await.unwrap();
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
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
            .await;
        assert!(endpoint.is_ok(), "{endpoint:?}");
    }

    #[tokio::test]
    async fn the_launch_gets_the_endpoint_s_port_and_key() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let specs = launcher.specs.clone();
        let server = server(launcher, Duration::from_secs(10));
        let endpoint = server
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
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
        let first = server.ensure(Path::new(BINARY), model).await.unwrap();
        alive.lock().unwrap()[0].store(false, Ordering::SeqCst);
        let second = server.ensure(Path::new(BINARY), model).await.unwrap();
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
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        server
            .ensure(Path::new(BINARY), Path::new("/m/b.gguf"))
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
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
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
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap_err();
        assert!(error.contains("did not answer"), "{error}");
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(server.endpoint_and_model().await.is_none());
    }

    #[tokio::test]
    async fn stop_ends_the_server() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(0));
        let alive = launcher.alive.clone();
        let server = server(launcher, Duration::from_secs(10));
        server
            .ensure(Path::new(BINARY), Path::new("/m/a.gguf"))
            .await
            .unwrap();
        server.stop().await;
        assert!(!alive.lock().unwrap()[0].load(Ordering::SeqCst));
        assert!(!server.is_running().await);
    }
}

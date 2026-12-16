//! A stand-in for a server: answers any path on the launch's port and keeps
//! the paths it was asked for; and the helpers the server's tests share.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub(crate) const HOST: &str =
    "/Applications/DanyWhere.app/Contents/Resources/danywhere-llm-host/danywhere-llm-host";

pub(crate) fn server(launcher: FakeLauncher, timeout: Duration) -> LocalServer {
    LocalServer::new(Box::new(launcher), timeout)
}

/// A preparation of `/m/a.gguf`.
pub(crate) fn prepare_spec() -> PrepareSpec {
    PrepareSpec {
        binary: PathBuf::from(HOST),
        model: PathBuf::from("/m/a.gguf"),
    }
}

/// A server with a preparation's stand-in that behaves as `behaviour`,
/// sharing the launcher's events.
pub(crate) fn preparing_server(
    launcher: FakeLauncher,
    behaviour: crate::local_llm::prepare::testing::Behaviour,
) -> (Arc<LocalServer>, crate::local_llm::prepare::testing::Record) {
    let mut preparer = crate::local_llm::prepare::testing::FakePreparer::new(behaviour);
    preparer.record.events = launcher.events.clone();
    let record = preparer.record.clone();
    let server = server(launcher, Duration::from_secs(10)).with_preparer(Box::new(preparer));
    (Arc::new(server), record)
}

/// Waits until the preparation's stand-in has started, at most 2 s.
pub(crate) async fn until_started(record: &crate::local_llm::prepare::testing::Record) {
    let waited = Instant::now();
    while record.starts.load(Ordering::SeqCst) == 0 && waited.elapsed() < Duration::from_secs(2) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// How the stand-in behaves after a launch.
#[derive(Clone, Copy)]
pub(crate) enum Behaviour {
    /// The health path answers 503 this many times, then 200.
    LoadsAfter(usize),
    /// The process ends before it answers.
    Exits,
    /// It runs but never answers.
    Hangs,
}

/// A gate a stand-in waits at while it is closed: open out of the box.
#[derive(Clone)]
pub(crate) struct Gate(Arc<(Mutex<bool>, std::sync::Condvar)>);

impl Default for Gate {
    fn default() -> Self {
        Self(Arc::new((Mutex::new(true), std::sync::Condvar::new())))
    }
}

impl Gate {
    pub(crate) fn close(&self) {
        *self.0 .0.lock().unwrap() = false;
    }
    pub(crate) fn open(&self) {
        *self.0 .0.lock().unwrap() = true;
        self.0 .1.notify_all();
    }
    pub(crate) fn is_open(&self) -> bool {
        *self.0 .0.lock().unwrap()
    }
    /// Blocks the thread until the gate is open.
    fn pass(&self) {
        let (open, opened) = &*self.0;
        let mut open = open.lock().unwrap();
        while !*open {
            open = opened.wait(open).unwrap();
        }
    }
}

pub(crate) struct FakeProcess {
    alive: Arc<AtomicBool>,
    task: Option<tokio::task::JoinHandle<()>>,
    stop_gate: Gate,
}

impl Process for FakeProcess {
    fn is_running(&mut self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    fn stop(&mut self) {
        // A helper that takes its time to end (it frees its memory).
        self.stop_gate.pass();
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
    /// "launch" for each launch, shared with a preparation's stand-in
    /// to see the order of things.
    pub(crate) events: Arc<Mutex<Vec<String>>>,
    /// While closed, a stop waits (the helper ends slowly).
    pub(crate) stop_gate: Gate,
    /// While closed, the health path answers 503 (the model loads).
    pub(crate) load_gate: Gate,
}

impl FakeLauncher {
    pub(crate) fn new(behaviour: Behaviour) -> Self {
        Self {
            behaviour,
            launches: Arc::new(AtomicUsize::new(0)),
            specs: Arc::new(Mutex::new(Vec::new())),
            alive: Arc::new(Mutex::new(Vec::new())),
            paths: Arc::new(Mutex::new(Vec::new())),
            events: Arc::new(Mutex::new(Vec::new())),
            stop_gate: Gate::default(),
            load_gate: Gate::default(),
        }
    }
}

async fn serve_health(
    listener: TcpListener,
    mut unavailable: usize,
    paths: Arc<Mutex<Vec<String>>>,
    loaded: Gate,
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
        let response = if !loaded.is_open() {
            "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        } else if unavailable > 0 {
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
        self.events.lock().unwrap().push("launch".to_string());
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
                    self.load_gate.clone(),
                )))
            }
            Behaviour::Exits => {
                alive.store(false, Ordering::SeqCst);
                None
            }
            Behaviour::Hangs => None,
        };
        Ok(Box::new(FakeProcess {
            alive,
            task,
            stop_gate: self.stop_gate.clone(),
        }))
    }
}

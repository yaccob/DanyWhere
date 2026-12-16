//! A stand-in for a server: names a port of its own as the helper does,
//! answers there the readiness question with the launch's key and any other
//! path, and keeps the paths it was asked for; and the helpers the server's
//! tests share.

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
    /// The readiness question answers 503 this many times, then 200.
    LoadsAfter(usize),
    /// The process ends before it answers.
    Exits,
    /// The process says that memory was missing and ends before it
    /// answers.
    ExitsOutOfMemory,
    /// It runs but never names a port, so it never answers.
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
    /// It said that memory was missing.
    out_of_memory: bool,
    task: Option<tokio::task::JoinHandle<()>>,
    stop_gate: Gate,
    /// The port it named.
    port: Option<u16>,
}

impl Process for FakeProcess {
    fn is_running(&mut self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    fn ran_out_of_memory(&mut self) -> bool {
        self.out_of_memory
    }
    fn port(&mut self) -> Option<u16> {
        self.port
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
    /// How the next launches behave.
    pub(crate) behaviour: Arc<Mutex<Behaviour>>,
    pub(crate) launches: Arc<AtomicUsize>,
    pub(crate) specs: Arc<Mutex<Vec<LaunchSpec>>>,
    /// The ports the stand-ins named, in the order of their launches
    /// (only those that named one).
    pub(crate) ports: Arc<Mutex<Vec<u16>>>,
    pub(crate) alive: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
    /// The paths the servers were asked for, in order.
    pub(crate) paths: Arc<Mutex<Vec<String>>>,
    /// "launch" for each launch, shared with a preparation's stand-in
    /// to see the order of things.
    pub(crate) events: Arc<Mutex<Vec<String>>>,
    /// While closed, a stop waits (the helper ends slowly).
    pub(crate) stop_gate: Gate,
    /// While closed, the readiness question answers 503 (the model loads).
    pub(crate) load_gate: Gate,
}

impl FakeLauncher {
    pub(crate) fn new(behaviour: Behaviour) -> Self {
        Self {
            behaviour: Arc::new(Mutex::new(behaviour)),
            launches: Arc::new(AtomicUsize::new(0)),
            specs: Arc::new(Mutex::new(Vec::new())),
            ports: Arc::new(Mutex::new(Vec::new())),
            alive: Arc::new(Mutex::new(Vec::new())),
            paths: Arc::new(Mutex::new(Vec::new())),
            events: Arc::new(Mutex::new(Vec::new())),
            stop_gate: Gate::default(),
            load_gate: Gate::default(),
        }
    }
}

/// What a stand-in answers a post-processing request: [`CHAT_TEXT`] in the
/// answer's list where the request asks with a schema, as the helper
/// answers one, else the text itself.
pub(crate) const CHAT_TEXT: &str = "Heute ist ein schöner Tag.";

/// The stand-in's answer, with a schema (`structured`) or without.
fn chat_answer(structured: bool) -> String {
    let content = if structured {
        serde_json::json!({ "parts": [CHAT_TEXT] }).to_string()
    } else {
        CHAT_TEXT.to_string()
    };
    let body = serde_json::json!({
        "choices": [{ "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }]
    })
    .to_string();
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// A request's head and its whole body, so that a client that sends a
/// long one isn't cut off.
async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut read = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(got) = stream.read(&mut buffer).await {
        if got == 0 {
            break;
        }
        read.extend_from_slice(&buffer[..got]);
        let text = String::from_utf8_lossy(&read);
        let Some(head_end) = text.find("\r\n\r\n") else {
            continue;
        };
        let length = text[..head_end]
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);
        if read.len() >= head_end + 4 + length {
            break;
        }
    }
    String::from_utf8_lossy(&read).into_owned()
}

async fn serve_health(
    listener: TcpListener,
    mut unavailable: usize,
    paths: Arc<Mutex<Vec<String>>>,
    loaded: Gate,
    key: String,
) {
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let request = read_request(&mut stream).await;
        if let Some(path) = request.split_whitespace().nth(1) {
            paths.lock().unwrap().push(path.to_string());
        }
        let chat = request
            .split_whitespace()
            .nth(1)
            .is_some_and(|path| path.ends_with("/chat/completions"));
        let ready = request.split_whitespace().nth(1) == Some(READY_PATH);
        let keyed = request.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("authorization")
                    && value.trim() == format!("Bearer {key}")
            })
        });
        let structured = request.contains("\"response_format\"");
        let answer;
        let response = if ready && !keyed {
            "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        } else if chat && loaded.is_open() {
            answer = chat_answer(structured);
            answer.as_str()
        } else if !loaded.is_open() {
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
        let behaviour = *self.behaviour.lock().unwrap();
        let (task, port) = match behaviour {
            Behaviour::LoadsAfter(unavailable) => {
                let std_listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
                let port = std_listener.local_addr()?.port();
                std_listener.set_nonblocking(true)?;
                let listener = TcpListener::from_std(std_listener)?;
                let task = tokio::spawn(serve_health(
                    listener,
                    unavailable,
                    self.paths.clone(),
                    self.load_gate.clone(),
                    spec.api_key.clone(),
                ));
                (Some(task), Some(port))
            }
            Behaviour::Exits | Behaviour::ExitsOutOfMemory => {
                alive.store(false, Ordering::SeqCst);
                (None, None)
            }
            Behaviour::Hangs => (None, None),
        };
        self.ports.lock().unwrap().extend(port);
        Ok(Box::new(FakeProcess {
            alive,
            out_of_memory: matches!(behaviour, Behaviour::ExitsOutOfMemory),
            task,
            stop_gate: self.stop_gate.clone(),
            port,
        }))
    }
}

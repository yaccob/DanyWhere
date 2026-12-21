//! The helper process that holds a post-processing model: the Sharplight
//! helper `danywhere-llm-host` (`src-llm-host/`), which speaks OpenAI's API
//! on `127.0.0.1`.
//!
//! What it takes to start one and to know that it is ready: its command
//! line ([`arguments`]) and its variables ([`environment`]), neither of
//! which holds its key or its port, since every account on the computer can
//! read them; a key of its own for each start, handed over as the first
//! line of its standard input ([`hand_over`]); the port it took itself and
//! names on its standard output ([`PORT_LINE`]); the wait until it answers
//! the question with the key there ([`start`]); and the process behind a
//! trait ([`Launcher`], [`Process`]), so that tests start a stand-in. The
//! helper ends by itself when its standard input closes, so it never
//! outlives the program that started it.
//!
//! Who holds the helper, and for how long, is the caller's: the app keeps
//! one for the local model and stops it for another model or a preparation
//! (its `local_llm::server`), the program `danywhere-server` keeps one per
//! model it offers for as long as it runs.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The Sharplight helper's file name (`.exe` on Windows).
pub const SHARPLIGHT_HOST: &str = "danywhere-llm-host";

/// The question that says the helper is ready: it answers 200 only when
/// asked with its key as a bearer token (`src-llm-host/Server.cs`,
/// `Readiness`), and it listens only once the model is loaded. A program
/// that answers without knowing the key is not the helper. (Sharplight's
/// `/health/live` asks for no key; since Sharplight 0.5 `/health/ready`
/// answers 200 only while the model is resident.)
pub const READY_PATH: &str = "/danywhere/ready";

/// How the helper's line on its standard output begins that names the port
/// it took (`--listen http://127.0.0.1:0`): this, then the port. Nothing
/// else on that output counts, and nobody but the process that was started
/// writes to its pipe.
pub const PORT_LINE: &str = "danywhere-llm-host port ";

/// The port a line of the helper's standard output names ([`PORT_LINE`]);
/// `None` for any other line, and for a port that is none (0 or not a
/// number).
pub fn port_of_line(line: &str) -> Option<u16> {
    let port = line.strip_prefix(PORT_LINE)?.trim().parse::<u16>().ok()?;
    (port != 0).then_some(port)
}

/// The text a [`PORT_LINE`] names where it names no port the app can read
/// (none, 0, not a number, past 65535), cut short for an error and the log;
/// `None` for any other line and for a readable one.
pub fn unreadable_port_of_line(line: &str) -> Option<String> {
    let said = line.strip_prefix(PORT_LINE)?.trim();
    if port_of_line(line).is_some() {
        return None;
    }
    Some(said.chars().take(UNREADABLE_SHOWN).collect())
}

/// How many characters of an unreadable port an error shows.
const UNREADABLE_SHOWN: usize = 40;

/// Context for frame, prompts, context block, dictation and answer: the
/// user's own prompt is about 1300 tokens, a full context block about 1300.
/// The number lives in the core, which sizes the answer by it
/// (`llm_timeouts::local_answer_limit`).
pub const CONTEXT_TOKENS: u32 = danywhere_core::llm_timeouts::LOCAL_CONTEXT_TOKENS;

/// The app ends its helper, and with it the model, after this long without
/// a request (the app's `local_llm/server/idle.rs`); the helper itself
/// never unloads it ([`arguments`]).
pub const IDLE_UNLOAD: Duration = Duration::from_secs(30 * 60);

/// Sharplight's slots in the app's helper: one. Since Sharplight
/// 0.6.0-alpha.1579 each slot keeps only the context it read itself, so a
/// second slot no longer holds a second warmed-up prompt (two prompts in
/// turn got 5 to 6 tokens from the cache with two slots as with one), it
/// costs memory (539 MB with Ministral 3 3B), and a dictation that arrives
/// while a long prompt is still being warmed up is read beside it instead
/// of after it: its first token came after 5.46 s with two slots, 2.53 s
/// with one, 3.31 s without any warm-up (M1 Pro, sidecar note
/// `2026-12-09_0148_versuch-sharplight-alpha-1579`). The preparation
/// compiles for this many, so the app's server must use as many.
pub const SHARPLIGHT_SLOTS: u32 = 1;

/// The slots of a helper the program `danywhere-server` holds
/// ([`server_arguments`]): it serves several people, and two of their
/// requests run at the same time instead of one after the other.
pub const SERVER_SLOTS: u32 = 2;

/// The variable that gives the Sharplight helper its storage. Without it,
/// Sharplight follows the `storage.json` of an installed Sharplight Studio.
pub const SHARPLIGHT_HOME_VAR: &str = "SHARPLIGHT_HOME";

/// How to start one server.
#[derive(Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub binary: PathBuf,
    pub model: PathBuf,
    /// The key of this start, which the launcher hands the helper over its
    /// standard input ([`hand_over`]) and nowhere else.
    pub api_key: String,
}

impl std::fmt::Debug for LaunchSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaunchSpec")
            .field("binary", &self.binary)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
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
/// on a port it takes itself (port 0, named on its output, [`PORT_LINE`]),
/// with a key it reads from its input (never an argument: every account on
/// the computer can read those); the context, one slot, the KV cache in 8
/// bits; it never
/// unloads the model by itself (`--idle-timeout 0`: the app ends it after
/// [`IDLE_UNLOAD`] and so knows at every moment whether the model is
/// loaded) and ends when its standard input closes.
/// It limits an answer to 2048 tokens by itself: a local model can run away
/// and write until the request times out.
pub fn arguments(spec: &LaunchSpec) -> Vec<String> {
    arguments_unloading_after(spec, None)
}

/// [`arguments`] for a helper that unloads the model after `idle` without a
/// request and loads it again with the next one; `None`: it keeps the model
/// for as long as it runs (`--idle-timeout 0`, which the helper reads as
/// "never": `src-llm-host/HostArguments.cs`, `Engine.cs`). A program that
/// serves others keeps its model, nobody there should wait for a load, and
/// it takes [`server_arguments`].
pub fn arguments_unloading_after(spec: &LaunchSpec, idle: Option<Duration>) -> Vec<String> {
    arguments_with(spec, idle, SHARPLIGHT_SLOTS)
}

/// The helper's arguments for a model of the program `danywhere-server`:
/// it never unloads the model, and it runs [`SERVER_SLOTS`] requests at
/// once.
pub fn server_arguments(spec: &LaunchSpec) -> Vec<String> {
    arguments_with(spec, None, SERVER_SLOTS)
}

fn arguments_with(spec: &LaunchSpec, idle: Option<Duration>, slots: u32) -> Vec<String> {
    let mut args = Vec::new();
    for (flag, value) in [
        ("--model", spec.model.to_string_lossy().into_owned()),
        ("--listen", LISTEN.to_string()),
    ] {
        args.push(flag.to_string());
        args.push(value);
    }
    args.extend(load_options_with(slots));
    args.push("--idle-timeout".to_string());
    // The helper takes whole seconds, and 0 means never: a time below a
    // second is one second, not "never".
    args.push(idle.map_or(0, |idle| idle.as_secs().max(1)).to_string());
    args.push("--exit-on-stdin-eof".to_string());
    args
}

/// How the app's helper loads the model: the context, one slot, the KV cache in
/// 8 bits. The server and the preparation (the app's `local_llm::prepare`)
/// load alike, and a preparation's marker records them.
pub fn load_options() -> Vec<String> {
    load_options_with(SHARPLIGHT_SLOTS)
}

fn load_options_with(slots: u32) -> Vec<String> {
    let mut args = Vec::new();
    for (flag, value) in [
        ("--ctx", CONTEXT_TOKENS.to_string()),
        ("--slots", slots.to_string()),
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

/// Where the helper listens: on this computer only, on a port it takes
/// itself. A port the app chose and let go of could be taken by another
/// program before the helper binds it.
const LISTEN: &str = "http://127.0.0.1:0";

/// What a helper's launcher does right after the spawn, for the app and for
/// the program `danywhere-server` alike: hands the helper `key` as the
/// first line of its standard input, which stays open as the helper's
/// lifeline, and reads its standard output to the end on a thread of its
/// own, for the port it names ([`PORT_LINE`]) and so that the helper never
/// waits for a full pipe. The child must have been spawned with both piped.
///
/// A key that can't be written (the helper ended at once) is no error here:
/// the wait for the helper finds it ended. `Err` only when no thread could
/// be started; the caller then ends the child.
pub fn hand_over(child: &mut std::process::Child, key: &str) -> io::Result<NamedPort> {
    use std::io::Write;
    if let Some(input) = child.stdin.as_mut() {
        let _ = input
            .write_all(format!("{key}\n").as_bytes())
            .and_then(|()| input.flush());
    }
    let named = NamedPort::default();
    if let Some(output) = child.stdout.take() {
        let port = named.clone();
        std::thread::Builder::new()
            .name("llm-helper-port".to_string())
            .spawn(move || {
                each_line(io::BufReader::new(output), |line| {
                    if let Some(said) = port_of_line(line) {
                        // The first port named counts.
                        let _ = port.0.set(said);
                    } else if let Some(said) = unreadable_port_of_line(line) {
                        let _ = port.1.set(said);
                    }
                    true
                });
            })?;
    }
    Ok(named)
}

/// The port a helper named on its standard output, once it has
/// ([`hand_over`]).
#[derive(Clone, Default)]
pub struct NamedPort(
    Arc<std::sync::OnceLock<u16>>,
    Arc<std::sync::OnceLock<String>>,
);

impl NamedPort {
    /// What the helper named as its port where the app can't read it.
    pub fn unreadable(&self) -> Option<String> {
        self.1.get().cloned()
    }

    pub fn get(&self) -> Option<u16> {
        self.0.get().copied()
    }
}

/// A new key for one start: 32 random bytes as hex.
fn new_api_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("No random key: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// What the error of a helper that ended while it loaded adds when the
/// helper had said that memory was missing ([`Process::ran_out_of_memory`]);
/// `danywhere_core::memory_shortage` knows the words.
pub const OUT_OF_MEMORY: &str = "out of memory";

/// How long a helper that ended is given to have its last lines read.
const LAST_LINES_WITHIN: Duration = Duration::from_millis(500);

/// How often the helper is looked at while the model loads.
const HEALTH_POLL: Duration = Duration::from_millis(200);

/// Waits until `process` has named its port and answers [`READY_PATH`]
/// there with 200 when asked with `key`; gives the port. Fails when
/// `process` ends or `timeout` passes, whether it named no port or never
/// answered there: either way it did not answer.
async fn wait_ready(
    process: &mut dyn Process,
    key: &str,
    timeout: Duration,
) -> Result<u16, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    loop {
        if !process.is_running() {
            let ended = match process.ended_with() {
                Some(status) => {
                    format!("The local model's server ended while it was loading ({status})")
                }
                None => "The local model's server ended while it was loading".to_string(),
            };
            // DanyWhere: why, where it said that memory was missing; in our
            // own words, never its line.
            return Err(if process.ran_out_of_memory() {
                format!("{ended}: {OUT_OF_MEMORY}")
            } else {
                ended
            });
        }
        if let Some(port) = process.port() {
            let url = format!("http://127.0.0.1:{port}{READY_PATH}");
            if let Ok(response) = client.get(&url).bearer_auth(key).send().await {
                if response.status().is_success() {
                    return Ok(port);
                }
            }
        }
        if process.port().is_none() {
            if let Some(said) = process.unreadable_port() {
                log::warn!("The local model's server named an unreadable port: {said:?}");
                return Err(format!(
                    "The local model's server named an unreadable port: {said:?}"
                ));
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
    /// The port it said it listens on ([`PORT_LINE`]), once it has; only
    /// this process's own word counts.
    fn port(&mut self) -> Option<u16>;
    /// What it named as its port where that isn't a port ([`PORT_LINE`]),
    /// cut short; it will never name another that counts.
    fn unreadable_port(&mut self) -> Option<String> {
        None
    }
    /// How it ended, as the system says it (`exit status: 134`, `exit
    /// code: 0xc0000135`), once it has; `None` while it runs or where
    /// nothing is known.
    fn ended_with(&mut self) -> Option<String> {
        None
    }
    /// Whether, once it has ended, it had said in a line of its own
    /// ([`own_line`]) that memory was missing
    /// (`danywhere_core::memory_shortage`).
    fn ran_out_of_memory(&mut self) -> bool {
        false
    }
}

/// Starts server processes; tests start a stand-in.
pub trait Launcher: Send + Sync {
    fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>>;
}

/// How every line begins that the helper writes itself (`src-llm-host/`):
/// its Sharplight and its storage, what it serves and where, and why it
/// couldn't load its model.
pub const OWN_LINE: &str = "danywhere-llm-host: ";

/// What a line of the helper's output says for a log; `None` for a line
/// that isn't the helper's own ([`OWN_LINE`]): what Sharplight and its web
/// server write is dropped, since nobody has read that they never repeat a
/// request.
pub fn own_line(line: &str) -> Option<&str> {
    line.strip_prefix(OWN_LINE)
}

/// Starts the real helper, its own lines ([`own_line`]) into
/// `<log_dir>/danywhere-llm-host.log` (the last start only), as the
/// program `danywhere-server` lets only them into its log.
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
            // Its own lines go to standard error, the port it took to
            // standard output.
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        apply_environment(&mut command, &self.sharplight_home)?;
        // The key is the input's first line; then the helper ends when its
        // input closes: the pipe stays open as long as the child is held,
        // and closes with DanyWhere.
        command.stdin(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for a helper of a windowed app.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let named_port = match hand_over(&mut child, &spec.api_key) {
            Ok(named) => named,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let out_of_memory = Arc::new(AtomicBool::new(false));
        let mut output_read = None;
        if let Some(output) = child.stderr.take() {
            let said = Arc::clone(&out_of_memory);
            let (read, all_read) = std::sync::mpsc::channel::<()>();
            output_read = Some(all_read);
            // Without a reader the helper would wait for a full pipe one day.
            if let Err(error) = std::thread::Builder::new()
                .name("llm-helper-output".to_string())
                .spawn(move || {
                    keep_own_lines(io::BufReader::new(output), log, &said);
                    drop(read);
                })
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        let pid_file = self.pid_file();
        let _ = std::fs::write(&pid_file, child.id().to_string());
        Ok(Box::new(ChildProcess {
            child,
            pid_file,
            out_of_memory,
            output_read,
            named_port,
        }))
    }
}

/// Writes the helper's own lines of `output` to `log`, until the helper
/// ends, and notes in `out_of_memory` when one says that memory was
/// missing (`danywhere_core::memory_shortage`).
fn keep_own_lines(output: impl io::BufRead, mut log: std::fs::File, out_of_memory: &AtomicBool) {
    use std::io::Write;
    each_line(output, |line| {
        let Some(own) = own_line(line) else {
            return true;
        };
        if danywhere_core::memory_shortage::says_too_little_memory(own) {
            out_of_memory.store(true, Ordering::SeqCst);
        }
        writeln!(log, "{line}").is_ok()
    });
}

/// Hands `each` every line of `output`, without its line end, until
/// `output` ends or `each` says `false`. A line that isn't UTF-8 (.NET
/// writes standard error in the console's code page on Windows) comes with
/// U+FFFD in place of what can't be read, and the lines after it still
/// come.
pub fn each_line(mut output: impl io::BufRead, mut each: impl FnMut(&str) -> bool) {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match output.read_until(b'\n', &mut bytes) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        }
        let line = String::from_utf8_lossy(&bytes);
        let line = line.trim_end_matches(['\n', '\r']);
        if !each(line) {
            return;
        }
    }
}

struct ChildProcess {
    child: std::process::Child,
    pid_file: PathBuf,
    /// A line of its own said that memory was missing.
    out_of_memory: Arc<AtomicBool>,
    /// Ends once its output has been read to the end.
    output_read: Option<std::sync::mpsc::Receiver<()>>,
    /// The port it named.
    named_port: NamedPort,
}

impl Process for ChildProcess {
    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn ended_with(&mut self) -> Option<String> {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| status.to_string())
    }

    fn port(&mut self) -> Option<u16> {
        self.named_port.get()
    }

    fn unreadable_port(&mut self) -> Option<String> {
        self.named_port.unreadable()
    }

    fn ran_out_of_memory(&mut self) -> bool {
        // Its last lines may still be on their way to the reader.
        if let Some(all_read) = self.output_read.take() {
            let _ = all_read.recv_timeout(LAST_LINES_WITHIN);
        }
        self.out_of_memory.load(Ordering::SeqCst)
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

/// A helper that was started and has answered the question with its key.
pub struct Started {
    pub process: Box<dyn Process>,
    /// Where it answers, with the key of this start.
    pub endpoint: Endpoint,
}

/// Starts the helper `binary` with `model` and a new key, and waits until
/// it has named its port and answers the question with the key there
/// ([`READY_PATH`]); stops it when it doesn't within `health_timeout`, or
/// ends before.
///
/// Why it failed goes to the log here, as the system said it: the error
/// holds our own words and the system's, never a person's or a provider's,
/// and further up it only reaches the log as a length
/// (`FailureReason::Other`).
pub async fn start(
    launcher: &dyn Launcher,
    binary: &Path,
    model: &Path,
    health_timeout: Duration,
) -> Result<Started, String> {
    let started = start_unlogged(launcher, binary, model, health_timeout).await;
    if let Err(error) = &started {
        log::error!("{error}");
    }
    started
}

async fn start_unlogged(
    launcher: &dyn Launcher,
    binary: &Path,
    model: &Path,
    health_timeout: Duration,
) -> Result<Started, String> {
    let spec = LaunchSpec {
        binary: binary.to_path_buf(),
        model: model.to_path_buf(),
        api_key: new_api_key()?,
    };
    log::info!("Starting the local model's server with {}", model.display());
    let started = std::time::Instant::now();
    let mut process = launcher
        .launch(&spec)
        .map_err(|error| format!("The local model's server did not start: {error}"))?;
    let port = match wait_ready(process.as_mut(), &spec.api_key, health_timeout).await {
        Ok(port) => port,
        Err(error) => {
            process.stop();
            return Err(error);
        }
    };
    log::info!(
        "The local model's server is ready on port {port} after {:?}",
        started.elapsed()
    );
    Ok(Started {
        process,
        endpoint: Endpoint {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: spec.api_key,
        },
    })
}

/// A stand-in for the helper (`helper/testing.rs`).
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{Behaviour, FakeLauncher};
    use super::*;
    use std::sync::atomic::Ordering;

    const HOST: &str =
        "/Applications/DanyWhere.app/Contents/Resources/danywhere-llm-host/danywhere-llm-host";

    fn spec() -> LaunchSpec {
        LaunchSpec {
            binary: PathBuf::from(HOST),
            model: PathBuf::from("/Users/a/Library/Application Support/x/models/llm/m.gguf"),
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
    fn the_server_listens_only_on_this_computer_on_a_port_it_takes_itself() {
        for args in [arguments(&spec()), server_arguments(&spec())] {
            assert_eq!(value_after(&args, "--listen"), Some("http://127.0.0.1:0"));
            assert!(!args.iter().any(|arg| arg.contains("0.0.0.0")));
            assert!(!args.iter().any(|arg| arg.contains("k3y")), "{args:?}");
            assert!(!args.iter().any(|arg| arg == "--api-key"), "{args:?}");
        }
    }

    #[test]
    fn only_the_helper_s_port_line_names_a_port() {
        assert_eq!(port_of_line("danywhere-llm-host port 54321"), Some(54321));
        assert_eq!(port_of_line("danywhere-llm-host port 54321\r"), Some(54321));
        for line in [
            "",
            "danywhere-llm-host port 0",
            "danywhere-llm-host port",
            "danywhere-llm-host port 70000",
            "danywhere-llm-host port -1",
            "danywhere-llm-host port 54321 and more",
            "danywhere-llm-host: serving 'm' on http://127.0.0.1:54321",
            "info: Now listening on: http://127.0.0.1:54321",
            " danywhere-llm-host port 54321",
        ] {
            assert_eq!(port_of_line(line), None, "{line}");
        }
    }

    /// The helper writes the port line and answers the readiness question
    /// as these constants say (`src-llm-host/Readiness.cs`).
    #[test]
    fn the_port_line_and_the_readiness_question_are_the_helper_s() {
        let helper = include_str!("../../../../src-llm-host/Readiness.cs");
        assert!(
            helper.contains(&format!("PortLinePrefix = \"{PORT_LINE}\";")),
            "the port line"
        );
        assert!(
            helper.contains(&format!("Path = \"{READY_PATH}\";")),
            "the readiness question"
        );
    }

    /// The key goes over the helper's input as one line, and its standard
    /// output names the port; lines before it, and after, don't matter.
    #[cfg(unix)]
    #[test]
    fn the_key_goes_in_as_a_line_and_the_port_comes_out_as_one() {
        use std::process::{Command, Stdio};
        let mut child = Command::new("sh")
            .args([
                "-c",
                "IFS= read -r key; echo 'Microsoft.AspNetCore: hello'; \
                 echo \"danywhere-llm-host port 4$key\"; \
                 echo 'danywhere-llm-host port 5'; cat > /dev/null",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let named = hand_over(&mut child, "321").unwrap();
        let waited = std::time::Instant::now();
        while named.get().is_none() && waited.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(named.get(), Some(4321));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(named.get(), Some(4321), "the first port named counts");
        assert!(
            matches!(child.try_wait(), Ok(None)),
            "its input stays open after the key"
        );
        drop(child.stdin.take());
        let ended = child.wait().unwrap();
        assert!(ended.success(), "it ends with its input");
    }

    /// A helper that knows another key (a program on a port the app was
    /// told by somebody else) is not ready, however long it is asked.
    #[tokio::test]
    async fn a_helper_that_refuses_the_key_is_not_ready() {
        let launcher = FakeLauncher::new(Behaviour::KnowsAnotherKey);
        let error = start(
            &launcher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_millis(700),
        )
        .await
        .err()
        .expect("it never answered the question with the key");
        assert!(error.contains("did not answer within"), "{error}");
        assert!(!launcher.health_paths().is_empty(), "it was asked");
        assert!(
            !launcher.alive()[0].load(Ordering::SeqCst),
            "it was stopped"
        );
    }

    #[test]
    fn the_server_runs_the_model_as_the_helper_s_contract_says() {
        let args = arguments(&spec());
        assert_eq!(
            value_after(&args, "--model"),
            Some("/Users/a/Library/Application Support/x/models/llm/m.gguf")
        );
        assert_eq!(value_after(&args, "--ctx"), Some("8192"));
        assert_eq!(value_after(&args, "--slots"), Some("1"));
        assert_eq!(value_after(&args, "--kv-tokens"), Some("8192"));
        assert_eq!(value_after(&args, "--kv-type"), Some("q8_0"));
        assert_eq!(value_after(&args, "--idle-timeout"), Some("0"));
        assert_eq!(args.last().map(String::as_str), Some("--exit-on-stdin-eof"));
    }

    /// The app's helper serves one person: one slot, where a dictation that
    /// arrives while its prompt is still being warmed up waits behind the
    /// warm-up and finds it (Sharplight 0.6.0-alpha.1579 on an M1 Pro: the
    /// first token after 2.53 s with one slot, 5.46 s with two, sidecar note
    /// `2026-12-09_0148_versuch-sharplight-alpha-1579`). The server's
    /// helper serves several people at once and keeps two.
    #[test]
    fn the_app_s_helper_has_one_slot_and_the_server_s_two() {
        let app = arguments(&spec());
        let server = server_arguments(&spec());
        assert_eq!(value_after(&app, "--slots"), Some("1"));
        assert_eq!(value_after(&server, "--slots"), Some("2"));
        assert_eq!(value_after(&server, "--idle-timeout"), Some("0"));
        let without_slots = |args: &[String]| -> Vec<String> {
            let at = args
                .iter()
                .position(|arg| arg == "--slots")
                .expect("--slots");
            let mut rest = args.to_vec();
            rest.drain(at..=at + 1);
            rest
        };
        assert_eq!(
            without_slots(&server),
            without_slots(&arguments_unloading_after(&spec(), None)),
            "the slots are the only difference to a helper that never unloads"
        );
    }

    /// The helper's own tests (`src-llm-host-tests/ContractTests.cs`) check
    /// that it accepts exactly these arguments, read from the same file.
    #[test]
    fn the_server_s_arguments_are_the_helper_s_contract() {
        let contract: Vec<&str> =
            include_str!("../../../../src-llm-host-tests/Contract/serve.args.txt")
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
        danywhere_core::test_program::write(
            &path,
            "#!/bin/sh\n\
             printf '%s\\n' \"$SHARPLIGHT_HOME\" \"$@\" > \"$SHARPLIGHT_HOME/../seen\"\n\
             cat > /dev/null\n",
        );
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

    /// The helper's file in the log folder, which people send, holds the helper's own lines only, as the
    /// server's log does: what Sharplight and its web server write could
    /// repeat a request.
    #[cfg(unix)]
    #[test]
    fn the_helper_s_file_holds_its_own_lines_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = dir.path().join("danywhere-llm-host");
        danywhere_core::test_program::write(
            &binary,
            "#!/bin/sh\n\
             echo 'danywhere-llm-host: serving on 127.0.0.1' >&2\n\
             echo 'info: request body: Zitronenfalter tanzen' >&2\n\
             echo 'Microsoft.AspNetCore: Zitronenfalter tanzen'\n\
             echo 'danywhere-llm-host: cannot serve m.gguf: Access is denied' >&2\n\
             cat > /dev/null\n",
        );
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut process = launcher.launch(&LaunchSpec { binary, ..spec() }).unwrap();
        let read = || std::fs::read_to_string(launcher.log_file()).unwrap_or_default();
        assert!(
            wait_until(|| read().contains("Access is denied")),
            "{}",
            read()
        );
        process.stop();
        let logged = read();
        assert!(!logged.contains("Zitronenfalter"), "{logged}");
        assert_eq!(
            logged.lines().collect::<Vec<_>>(),
            [
                "danywhere-llm-host: serving on 127.0.0.1",
                "danywhere-llm-host: cannot serve m.gguf: Access is denied",
            ]
        );
    }

    /// .NET writes standard error in the console's code page on Windows: a
    /// line that isn't UTF-8 (a models' folder under `C:\Users\Müller`)
    /// doesn't end the helper's file, and what comes after it stays.
    #[test]
    fn a_line_that_isn_t_utf8_keeps_the_lines_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("helper.log");
        let output: &[u8] = b"danywhere-llm-host: models in C:\\Users\\M\x81ller\\models\r\n\
              danywhere-llm-host: cannot serve m.gguf: out of memory\r\n";
        let out_of_memory = AtomicBool::new(false);
        keep_own_lines(
            output,
            std::fs::File::create(&path).unwrap(),
            &out_of_memory,
        );
        assert!(
            out_of_memory.load(Ordering::SeqCst),
            "its last line says so"
        );
        let logged = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            logged.lines().collect::<Vec<_>>(),
            [
                "danywhere-llm-host: models in C:\\Users\\M\u{fffd}ller\\models",
                "danywhere-llm-host: cannot serve m.gguf: out of memory",
            ]
        );
    }

    /// A helper that crashes before it says anything of its own (a missing
    /// library, an exception nobody caught) leaves its exit code in the log.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_helper_that_ends_while_loading_names_its_exit_code() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = dir.path().join("danywhere-llm-host");
        danywhere_core::test_program::write(&binary, "#!/bin/sh\nexit 134\n");
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (result, lines) = logged_during(start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        ))
        .await;
        let error = result.err().expect("it ended");
        assert!(error.contains("ended while it was loading"), "{error}");
        assert!(error.contains("134"), "{error}");
        assert!(lines.iter().any(|line| line.contains("134")), "{lines:?}");
    }

    /// A helper that said, while it loaded, that memory was missing (a game
    /// holds the graphics memory) and ended: the error says so in our own
    /// words, for the notice (`memory_shortage`), and holds nothing of the
    /// helper's line: no path, no message.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_helper_that_ended_for_want_of_memory_says_so() {
        for (said, out_of_memory) in [
            (
                "Insufficient memory to continue the execution of the program.",
                true,
            ),
            ("VulkanException: ErrorOutOfDeviceMemory", true),
            (
                "Insufficient Memory (00000008:kIOGPUCommandBufferCallbackErrorOutOfMemory)",
                true,
            ),
            (
                "Could not find file '/Users/Kapuzinerkresse/m.gguf'.",
                false,
            ),
            ("Access is denied", false),
        ] {
            let error = ended_saying(said).await;
            assert!(error.contains("ended while it was loading"), "{error}");
            assert_eq!(error.ends_with(": out of memory"), out_of_memory, "{error}");
            assert_eq!(
                danywhere_core::memory_shortage::says_too_little_memory(&error),
                out_of_memory,
                "{error}"
            );
            assert!(!error.contains("Kapuzinerkresse"), "{error}");
            assert!(!error.contains(said), "{error}");
        }
    }

    /// The error of a start whose helper wrote `said` as its own line and
    /// ended.
    #[cfg(unix)]
    async fn ended_saying(said: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = dir.path().join("danywhere-llm-host");
        danywhere_core::test_program::write(&binary, &format!(
                "#!/bin/sh\n\
                 echo 'warn: Sharplight: {said}' >&2\n\
                 echo \"danywhere-llm-host: cannot serve /Users/Kapuzinerkresse/m.gguf: {said}\" >&2\n\
                 exit 1\n"
            ));
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        )
        .await
        .err()
        .expect("it ended")
    }

    #[tokio::test]
    async fn a_stand_in_that_ended_for_want_of_memory_says_so() {
        let launcher = FakeLauncher::new(Behaviour::ExitsOutOfMemory);
        let error = start(
            &launcher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        )
        .await
        .err()
        .expect("it ended");
        assert_eq!(
            error,
            "The local model's server ended while it was loading: out of memory"
        );
    }

    // A program that serves others (`danywhere-server`) keeps its model for
    // as long as it runs; the app's helper never unloads it by itself
    // either, since the app ends it after its idle time and so always knows
    // whether the model is loaded.
    #[test]
    fn a_helper_that_is_told_no_time_never_unloads_its_model() {
        let kept = arguments_unloading_after(&spec(), None);
        assert_eq!(value_after(&kept, "--idle-timeout"), Some("0"));
        assert_eq!(kept, arguments(&spec()));
        let unloading = arguments_unloading_after(&spec(), Some(IDLE_UNLOAD));
        assert_eq!(value_after(&unloading, "--idle-timeout"), Some("1800"));
    }

    #[test]
    fn a_time_to_unload_goes_out_in_whole_seconds_and_never_as_never() {
        let after = |idle: Duration| {
            let args = arguments_unloading_after(&spec(), Some(idle));
            value_after(&args, "--idle-timeout").map(str::to_string)
        };
        assert_eq!(after(Duration::from_secs(90)).as_deref(), Some("90"));
        // 0 would mean "never" to the helper.
        assert_eq!(after(Duration::from_millis(200)).as_deref(), Some("1"));
        assert_eq!(after(Duration::ZERO).as_deref(), Some("1"));
    }

    #[tokio::test]
    async fn a_started_helper_answers_where_its_launch_was_told_once_it_has_loaded() {
        let launcher = FakeLauncher::new(Behaviour::LoadsAfter(2));
        let started = start(
            &launcher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        )
        .await
        .expect("it loads");
        let spec = launcher.specs()[0].clone();
        assert_eq!(spec.binary, PathBuf::from(HOST));
        assert_eq!(spec.model, PathBuf::from("/m/a.gguf"));
        assert_eq!(
            started.endpoint.base_url,
            format!("http://127.0.0.1:{}/v1", launcher.ports()[0])
        );
        assert_eq!(started.endpoint.api_key, spec.api_key);
        assert!(started.endpoint.api_key.len() >= 32);
        // Asked until it answered 200, on the path that means ready, with
        // the key.
        let asked = launcher.health_paths();
        assert_eq!(asked.len(), 3, "{asked:?}");
        assert!(asked.iter().all(|path| path == READY_PATH), "{asked:?}");
        // The key of a start is in no text made of its endpoint.
        assert!(!format!("{:?}", started.endpoint).contains(&spec.api_key));
    }

    #[tokio::test]
    async fn a_helper_that_ends_while_it_loads_is_an_error() {
        let launcher = FakeLauncher::new(Behaviour::Exits);
        let error = start(
            &launcher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        )
        .await
        .err()
        .expect("it ended");
        assert!(error.contains("ended"), "{error}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_port_the_app_cannot_read_fails_at_once_and_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = recording_helper_then(
            dir.path(),
            &format!("echo '{PORT_LINE}seventy-thousand'; cat > /dev/null"),
        );
        let started = std::time::Instant::now();
        let error = start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_secs(180),
        )
        .await
        .err()
        .expect("an unreadable port is no start");
        assert!(started.elapsed() < Duration::from_secs(20), "{error}");
        assert!(error.contains("unreadable port"), "{error}");
        assert!(error.contains("seventy-thousand"), "{error}");
    }

    #[test]
    fn a_port_line_without_a_port_is_unreadable_and_any_other_line_is_not() {
        let said = |line: &str| unreadable_port_of_line(line);
        assert_eq!(said(&format!("{PORT_LINE}abc")).as_deref(), Some("abc"));
        assert_eq!(said(&format!("{PORT_LINE}0")).as_deref(), Some("0"));
        assert_eq!(said(&format!("{PORT_LINE}70000")).as_deref(), Some("70000"));
        assert_eq!(said(&format!("{PORT_LINE}")).as_deref(), Some(""));
        assert_eq!(said(&format!("{PORT_LINE}8080")), None);
        assert_eq!(said("something else"), None);
        let long = format!("{PORT_LINE}{}", "x".repeat(500));
        assert_eq!(said(&long).unwrap().chars().count(), UNREADABLE_SHOWN);
    }

    /// A stand-in helper that writes its arguments, its variables and the
    /// first line of its input beside it, and then runs until its input
    /// closes, never naming a port.
    #[cfg(unix)]
    fn recording_helper(dir: &Path) -> PathBuf {
        recording_helper_then(dir, "cat > /dev/null")
    }

    /// The same stand-in, ending once it has written what it got: a start
    /// returns as soon as it has ended, without waiting for its time limit.
    #[cfg(unix)]
    fn recording_helper_that_ends(dir: &Path) -> PathBuf {
        recording_helper_then(dir, "exit 1")
    }

    #[cfg(unix)]
    fn recording_helper_then(dir: &Path, then: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("danywhere-llm-host");
        danywhere_core::test_program::write(
            &path,
            &format!(
                "#!/bin/sh\n\
                 here=\"$SHARPLIGHT_HOME/..\"\n\
                 env > \"$here/env.part\" && mv \"$here/env.part\" \"$here/env\"\n\
                 printf '%s\\n' \"$@\" > \"$here/args.part\" && mv \"$here/args.part\" \"$here/args\"\n\
                 IFS= read -r key\n\
                 printf '%s' \"$key\" > \"$here/key.part\" && mv \"$here/key.part\" \"$here/key\"\n\
                 {then}\n"
            ),
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Another account on this computer can read a program's arguments
    /// (`ps`) and its variables (`/proc/<pid>/environ` as root, `ps e`):
    /// neither holds the key, which comes over the helper's input, nor a
    /// port the app chose, which another program could take first.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_started_helper_s_arguments_hold_neither_key_nor_port() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = recording_helper_that_ends(dir.path());
        let error = start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_secs(30),
        )
        .await
        .err()
        .expect("it ended without naming a port");
        // An error of its start (one Linux refused, say) would say so here.
        assert!(error.contains("ended while it was loading"), "{error}");
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name));
        let args = read("args").expect("the helper ran");
        let args: Vec<&str> = args.lines().collect();
        let key = read("key").expect("the helper read a line of its input");
        assert_eq!(key.len(), 64, "the key, as hex");
        assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(!args.iter().any(|arg| arg.contains(&key)), "{args:?}");
        assert!(!args.contains(&"--api-key"), "{args:?}");
        assert!(!read("env").unwrap().contains(&key));
        // The helper takes a free port itself.
        assert_eq!(
            value_after_str(&args, "--listen"),
            Some("http://127.0.0.1:0")
        );
    }

    #[cfg(unix)]
    fn value_after_str<'a>(args: &[&'a str], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|arg| *arg == flag)
            .and_then(|at| args.get(at + 1))
            .copied()
    }

    /// Starts the helper and, beside it, a stranger: a program of another
    /// account that took the port the helper's arguments name (or, where
    /// they name none, any port) and answers 200 to whatever it is asked.
    #[cfg(unix)]
    struct StrangerBeside {
        helper: ProcessLauncher,
        stranger: std::sync::Mutex<Option<crate::http_stub::HttpStub>>,
    }

    #[cfg(unix)]
    impl Launcher for StrangerBeside {
        fn launch(&self, spec: &LaunchSpec) -> io::Result<Box<dyn Process>> {
            let args = arguments(spec);
            let port = value_after(&args, "--listen")
                .and_then(|listen| listen.rsplit(':').next())
                .and_then(|port| port.parse::<u16>().ok())
                .unwrap_or(0);
            let exchange = crate::http_stub::Exchange::default();
            for _ in 0..100 {
                exchange.reply(crate::http_stub::Reply::status(200, "{}"));
            }
            *self.stranger.lock().unwrap() = Some(crate::http_stub::HttpStub::on(port, exchange)?);
            self.helper.launch(spec)
        }
    }

    /// The app chose a free port, let go of it and started the helper: in
    /// between another program could take it, and its 200 meant ready. Now
    /// only the port the started process names counts, and only once the
    /// question with the key is answered there.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_stranger_who_answers_200_on_a_port_is_not_taken_for_the_helper() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = StrangerBeside {
            helper: ProcessLauncher {
                log_dir: dir.path().join("logs"),
                sharplight_home: dir.path().join("sharplight"),
            },
            stranger: std::sync::Mutex::new(None),
        };
        let binary = recording_helper(dir.path());
        let result = start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_millis(1500),
        )
        .await;
        let error = result.err().expect("the stranger is no helper");
        assert!(error.contains("did not answer within"), "{error}");
    }

    /// A helper that runs and never names its port fails as one that never
    /// answers: the same error, after the same time, and it is stopped.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_helper_that_never_names_its_port_fails_as_one_that_never_answers() {
        let limit = Duration::from_millis(1200);
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = recording_helper(dir.path());
        let began = std::time::Instant::now();
        let silent = start(&launcher, &binary, Path::new("/m/a.gguf"), limit)
            .await
            .err()
            .expect("it never named its port");
        let silent_took = began.elapsed();
        let hanging = FakeLauncher::new(Behaviour::Hangs);
        let began = std::time::Instant::now();
        let hung = start(&hanging, Path::new(HOST), Path::new("/m/a.gguf"), limit)
            .await
            .err()
            .expect("it never answered");
        let hung_took = began.elapsed();
        assert_eq!(silent, hung);
        assert!(silent.contains("did not answer within"), "{silent}");
        for took in [silent_took, hung_took] {
            assert!(took >= limit, "{took:?}");
            assert!(took < limit + Duration::from_millis(800), "{took:?}");
        }
        assert!(!launcher.pid_file().exists(), "the helper was stopped");
    }

    /// The key of a start stands in no line of the app's log, nor in the
    /// helper's file, nor in a launch's `Debug`.
    #[cfg(unix)]
    #[tokio::test]
    async fn no_log_holds_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = ProcessLauncher {
            log_dir: dir.path().join("logs"),
            sharplight_home: dir.path().join("sharplight"),
        };
        let binary = recording_helper_that_ends(dir.path());
        let (result, lines) = logged_during(start(
            &launcher,
            &binary,
            Path::new("/m/a.gguf"),
            Duration::from_secs(30),
        ))
        .await;
        let error = result.err().expect("it ended without naming a port");
        assert!(error.contains("ended while it was loading"), "{error}");
        let key = std::fs::read_to_string(dir.path().join("key")).expect("a key was handed over");
        assert!(!key.is_empty());
        assert!(!lines.is_empty());
        assert!(!lines.iter().any(|line| line.contains(&key)), "{lines:?}");
        let file = std::fs::read_to_string(launcher.log_file()).unwrap_or_default();
        assert!(!file.contains(&key));
        // A stand-in's start that loads: its lines and its launch's text.
        let fake = FakeLauncher::new(Behaviour::LoadsAfter(1));
        let (started, lines) = logged_during(start(
            &fake,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        ))
        .await;
        let started = started.expect("it loads");
        let key = &started.endpoint.api_key;
        assert!(
            !lines.iter().any(|line| line.contains(key.as_str())),
            "{lines:?}"
        );
        assert!(!format!("{:?}", fake.specs()[0]).contains(key.as_str()));
    }

    /// A launch the system refuses, as a virus scanner refuses one.
    struct RefusedLauncher;

    impl Launcher for RefusedLauncher {
        fn launch(&self, _: &LaunchSpec) -> io::Result<Box<dyn Process>> {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Access is denied. (os error 5)",
            ))
        }
    }

    /// Lines this test's thread logged while `run` ran.
    async fn logged_during<T>(run: impl std::future::Future<Output = T>) -> (T, Vec<String>) {
        danywhere_core::log_capture::start();
        let before = danywhere_core::log_capture::mine().len();
        let result = run.await;
        let lines = danywhere_core::log_capture::mine().split_off(before);
        (result, lines)
    }

    #[tokio::test]
    async fn why_the_helper_did_not_start_stands_in_the_log() {
        let (result, lines) = logged_during(start(
            &RefusedLauncher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        ))
        .await;
        assert!(result.is_err());
        assert!(
            lines
                .iter()
                .any(|line| line.contains("did not start") && line.contains("Access is denied")),
            "{lines:?}"
        );
    }

    #[tokio::test]
    async fn a_helper_that_ends_or_never_answers_says_so_in_the_log() {
        let (_, ended) = logged_during(start(
            &FakeLauncher::new(Behaviour::Exits),
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_secs(10),
        ))
        .await;
        assert!(
            ended
                .iter()
                .any(|line| line.contains("ended while it was loading")),
            "{ended:?}"
        );
        let (_, silent) = logged_during(start(
            &FakeLauncher::new(Behaviour::Hangs),
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_millis(600),
        ))
        .await;
        assert!(
            silent
                .iter()
                .any(|line| line.contains("did not answer within")),
            "{silent:?}"
        );
    }

    #[tokio::test]
    async fn a_helper_that_never_answers_is_stopped_after_its_time() {
        let launcher = FakeLauncher::new(Behaviour::Hangs);
        let error = start(
            &launcher,
            Path::new(HOST),
            Path::new("/m/a.gguf"),
            Duration::from_millis(600),
        )
        .await
        .err()
        .expect("it never answered");
        assert!(error.contains("did not answer"), "{error}");
        assert_eq!(launcher.launches(), 1);
        assert!(
            !launcher.alive()[0].load(Ordering::SeqCst),
            "the helper was stopped"
        );
    }
}

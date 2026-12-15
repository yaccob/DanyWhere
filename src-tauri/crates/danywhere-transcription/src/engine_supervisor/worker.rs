//! The worker process: the only place transcribe.cpp native code runs. Owns
//! the model, session and stream, and serves [`Request`]s until the parent
//! closes its stdin.
//!
//! A dedicated thread reads stdin so the parent's writes never block, and
//! the worker exits the moment the parent goes away, even if hung.
//!
//! DanyWhere: the one place that turns DanyWhere's own types
//! ([`crate::engine_types`], which the protocol carries) into
//! transcribe.cpp's and back (`run_options`, `transcript`, `capabilities`,
//! …); nothing else in the crate names transcribe.cpp's types.

use super::protocol::{device_key, read_message, write_message, DeviceInfo, Request, Response};
use super::{CPU_ONLY_FLAG, LOG_LEVEL_ENV};
use crate::engine_types as own;
use crate::engine_types::{DeviceSelector, LoadedInfo};
use danywhere_core::transcription_result::CutShort;
use log::{debug, error, warn, LevelFilter, Log, Metadata, Record};
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use transcribe_cpp::{
    Backend, BackendMask, DeviceType, ErrorKind, Feature, Model, ModelOptions, Session, Stream,
    StreamOptions, Transcript,
};

/// Prefix on worker log lines so the parent can tell them apart from raw
/// native output (e.g. a `GGML_ASSERT` message right before an abort).
pub(super) const LOG_LINE_PREFIX: &str = "\u{1}";

/// A request as handed from the stdin reader to the main loop.
struct Incoming {
    request: Request,
    pcm: Vec<f32>,
}

pub fn run() -> i32 {
    // The worker owns the per-run engine scratch, so it needs the same glibc
    // tuning as the app (#1792). Before anything allocates.
    crate::memory::init_allocator();
    #[cfg(unix)]
    ignore_app_signals();
    #[cfg(target_os = "linux")]
    set_process_name();
    // Take the real stdout for the protocol before any native code runs, and
    // point fd 1 at stderr: ggml writes to stdout in places, and any stray
    // byte there would corrupt the protocol stream.
    let protocol_out = match take_stdout_for_protocol() {
        Ok(file) => file,
        Err(e) => {
            eprintln!("transcribe worker: failed to claim stdout: {e}");
            return 2;
        }
    };
    init_logger();

    let (requests_tx, requests) = mpsc::channel();
    if let Err(e) = thread::Builder::new()
        .name("transcribe-worker-in".into())
        .spawn(move || read_requests(requests_tx))
    {
        error!("Failed to start the request reader: {}", e);
        return 2;
    }

    transcribe_cpp::init_logging();
    // Registering a GPU backend runs its driver code, so this is where a
    // broken driver crashes or hangs, before the hello is answered.
    let cpu_only = std::env::args_os().any(|arg| arg == CPU_ONLY_FLAG);
    inject_fault("init", !cpu_only);
    let init = if cpu_only {
        transcribe_cpp::init_backends_with(None::<&Path>, BackendMask::CPU)
    } else {
        transcribe_cpp::init_backends_default()
    };
    // Init only fails when no compute device registered at all, which no
    // other worker could fix either: the hello reports it.
    let init_error = init
        .err()
        .map(|e| format!("Failed to initialize transcribe.cpp backends: {e}"));
    debug!(
        "transcribe.cpp allowed backends: {:#x}",
        transcribe_cpp::allowed_backends().bits()
    );

    let mut output = protocol_out;
    let mut session: Option<(Session, LoadedInfo)> = None;

    while let Ok(Incoming { request, pcm }) = requests.recv() {
        let finished_run = matches!(request, Request::Run { .. });
        let response = match request {
            Request::Hello { list_devices } => match &init_error {
                Some(message) => Response::Error(message.clone()),
                None => Response::Hello {
                    devices: list_devices.then(|| {
                        inject_fault("list", !cpu_only);
                        transcribe_cpp::devices().iter().map(device_info).collect()
                    }),
                },
            },
            Request::Load {
                path,
                backend,
                device,
            } => {
                // Free any previous model first to avoid holding two at once.
                session = None;
                match load(&path, self::backend(backend), device) {
                    Ok(loaded) => {
                        let info = loaded.1.clone();
                        session = Some(loaded);
                        Response::Loaded(info)
                    }
                    Err(e) => Response::Error(e),
                }
            }
            Request::Run { options } => match session.as_mut() {
                Some((session, info)) => {
                    if inject_fault("run", info.on_gpu) {
                        injected_backend_error()
                    } else {
                        run_response(session.run(&pcm, &run_options(&options)))
                    }
                }
                None => not_loaded(),
            },
            Request::StreamBegin { run } => match session.as_mut() {
                Some((session, info)) => match begin_stream(session, &run) {
                    Ok(stream) => {
                        if write_message(&mut output, &Response::Ok, None).is_err() {
                            return 1;
                        }
                        let on_gpu = info.on_gpu;
                        if let Err(e) = serve_stream(stream, &requests, &mut output, on_gpu) {
                            error!("Protocol write failed during stream: {}", e);
                            return 1;
                        }
                        crate::memory::trim_freed_memory();
                        continue;
                    }
                    Err(e) => run_error(e),
                },
                None => not_loaded(),
            },
            Request::Feed | Request::Finalize { .. } | Request::StreamReset => {
                Response::Error("no active stream".to_string())
            }
        };
        if let Err(e) = write_message(&mut output, &response, None) {
            error!("Protocol write failed: {}", e);
            return 1;
        }
        // After the reply, so it never delays the transcript.
        if finished_run {
            drop(pcm);
            crate::memory::trim_freed_memory();
        }
    }
    // Unreachable in practice: the reader exits the process on EOF.
    0
}

/// The stdin reader. Forwards requests to the main loop, and ends the
/// process when the parent closes stdin (unload, quit, or the parent died).
/// Cancels never reach the worker: the parent kills it instead. `_exit`
/// skips C++ static destructors, so a model still alive at that point can't
/// trip ggml-metal's teardown asserts, and the OS reclaims its CPU and GPU
/// memory.
fn read_requests(requests: mpsc::Sender<Incoming>) -> ! {
    let mut input = BufReader::new(io::stdin().lock());
    loop {
        match read_message::<Request>(&mut input) {
            Ok(Some((request, pcm))) => {
                if requests.send(Incoming { request, pcm }).is_err() {
                    exit_now(1);
                }
            }
            Ok(None) => exit_now(0),
            Err(e) => {
                error!("Protocol read failed: {}", e);
                exit_now(1);
            }
        }
    }
}

fn exit_now(code: i32) -> ! {
    let _ = io::stderr().flush();
    // SAFETY: `_exit` only ends the process; nothing runs afterwards.
    unsafe { libc::_exit(code) }
}

/// Serve requests against an active stream until it is finalized or reset.
fn serve_stream(
    mut stream: Stream<'_>,
    requests: &mpsc::Receiver<Incoming>,
    output: &mut impl Write,
    on_gpu: bool,
) -> io::Result<()> {
    while let Ok(Incoming { request, pcm }) = requests.recv() {
        let (response, done) = match request {
            Request::Feed => {
                if inject_fault("feed", on_gpu) {
                    write_message(output, &injected_backend_error(), None)?;
                    continue;
                }
                match stream.feed(&pcm) {
                    Ok(update) => {
                        let text = (update.committed_changed || update.tentative_changed)
                            .then(|| stream_text(stream.text()));
                        let update = stream_update(update);
                        (Response::Fed { update, text }, false)
                    }
                    Err(e) => (run_error(e), false),
                }
            }
            Request::Finalize { want_language } => {
                if inject_fault("finalize", on_gpu) {
                    write_message(output, &injected_backend_error(), None)?;
                    break;
                }
                match stream.finalize() {
                    Ok(update) => {
                        let language = if want_language {
                            stream.snapshot().language
                        } else {
                            None
                        };
                        let text = stream_text(stream.text());
                        (
                            Response::Finalized {
                                update: stream_update(update),
                                text,
                                language,
                            },
                            true,
                        )
                    }
                    // Finalize ends the stream even when it fails.
                    Err(e) => (run_error(e), true),
                }
            }
            Request::StreamReset => {
                stream.reset();
                (Response::Ok, true)
            }
            _ => (
                Response::Error("a stream is active; finalize or reset it first".to_string()),
                false,
            ),
        };
        write_message(output, &response, None)?;
        if done {
            break;
        }
    }
    Ok(())
}

/// The response to a run. A decode transcribe.cpp stopped early, because
/// its output began repeating itself or it reached its most output, keeps
/// the text up to there (one copy of what repeated): that text goes back
/// with the reason, so the dictation keeps it.
fn run_response(result: Result<Transcript, transcribe_cpp::Error>) -> Response {
    use transcribe_cpp::Error::{OutputRepetition, OutputTruncated};
    match result {
        Ok(whole) => Response::Transcript(transcript(whole)),
        Err(OutputRepetition {
            partial: Some(partial),
            ..
        }) => Response::CutShort {
            transcript: transcript(*partial),
            cut: CutShort::Repetition,
        },
        Err(OutputTruncated {
            partial: Some(partial),
            ..
        }) => Response::CutShort {
            transcript: transcript(*partial),
            cut: CutShort::Limit,
        },
        Err(e) => run_error(e),
    }
}

fn not_loaded() -> Response {
    Response::Error("no model loaded".to_string())
}

/// A failed run, feed or finalize. A backend error (a lost GPU device, a
/// failed graph compute) can leave this process's backend unusable for
/// every later run, so it gets its own response and the parent replaces
/// the worker.
fn run_error(e: transcribe_cpp::Error) -> Response {
    if e.kind() == ErrorKind::Backend {
        Response::BackendError(e.to_string())
    } else {
        Response::Error(e.to_string())
    }
}

fn injected_backend_error() -> Response {
    Response::BackendError("injected backend error".to_string())
}

fn load(
    path: &Path,
    backend: Backend,
    selector: DeviceSelector,
) -> Result<(Session, LoadedInfo), String> {
    let device = match selector {
        DeviceSelector::Auto => None,
        DeviceSelector::Key(key) => {
            let found = transcribe_cpp::devices().into_iter().find(|d| {
                let info = device_info(d);
                info.is_gpu() && info.key == key
            });
            if found.is_none() {
                warn!(
                    "Stored transcribe GPU device '{}' is no longer available; using automatic device selection",
                    key
                );
            }
            found
        }
        DeviceSelector::Index(index) => {
            let device = transcribe_cpp::devices()
                .into_iter()
                .find(|d| d.index == Some(index))
                .ok_or_else(|| {
                    format!("No compute device with index {index} (see --list-devices)")
                })?;
            if matches!(device.device_type, DeviceType::Accel | DeviceType::Unknown) {
                return Err(format!(
                    "Device index {index} ({}) cannot host a model",
                    device.kind
                ));
            }
            Some(device)
        }
    };

    inject_fault("load", backend != Backend::Cpu);
    let model = Model::load_with(
        path,
        &ModelOptions {
            backend,
            device,
            ..Default::default()
        },
    )
    .map_err(|e| format!("Failed to load model: {e}"))?;
    let session = model
        .session()
        .map_err(|e| format!("Failed to create session: {e}"))?;
    let bound = model.device().ok().map(|d| device_info(&d));
    let backend_name = model.backend();
    let info = LoadedInfo {
        arch: model.arch(),
        variant: model.variant(),
        on_gpu: match &bound {
            Some(device) => device.is_gpu(),
            None => !backend_name.is_empty() && !backend_name.eq_ignore_ascii_case("cpu"),
        },
        backend: backend_name,
        device: bound
            .as_ref()
            .map(|d| d.label().to_string())
            .unwrap_or_else(|| "unknown".to_string()),
        capabilities: capabilities(
            model
                .capabilities()
                .map_err(|e| format!("Failed to read model capabilities: {e}"))?,
        ),
        supports_initial_prompt: model.supports(Feature::InitialPrompt),
        supports_long_form: model.supports(Feature::LongForm),
        supports_vocabulary: model.supports(Feature::Vocabulary),
    };
    Ok((session, info))
}

/// DanyWhere: where a model loads, as transcribe.cpp's backend request.
fn backend(accelerator: own::Accelerator) -> Backend {
    match accelerator {
        own::Accelerator::Auto => Backend::Auto,
        own::Accelerator::Cpu => Backend::Cpu,
    }
}

/// DanyWhere: a stream on the loaded model, with transcribe.cpp's stream
/// options as they come: `CommitPolicy::Auto`, and the family picks its own
/// streaming strategy (no family-specific extension).
fn begin_stream<'s>(
    session: &'s mut Session,
    run: &own::RunOptions,
) -> Result<Stream<'s>, transcribe_cpp::Error> {
    session.stream(&run_options(run), &StreamOptions::default())
}

/// DanyWhere: a run's options as transcribe.cpp's. Every field DanyWhere
/// doesn't set keeps transcribe.cpp's default.
fn run_options(run: &own::RunOptions) -> transcribe_cpp::RunOptions {
    transcribe_cpp::RunOptions {
        task: match run.task {
            own::Task::Transcribe => transcribe_cpp::Task::Transcribe,
            own::Task::Translate => transcribe_cpp::Task::Translate,
        },
        language: run.language.clone(),
        target_language: run.target_language.clone(),
        vocabulary: run.vocabulary.clone(),
        ..Default::default()
    }
}

/// DanyWhere: what DanyWhere reads of a run's transcript: its text and the
/// language the model detected.
fn transcript(whole: Transcript) -> own::Transcript {
    own::Transcript {
        text: whole.text,
        language: whole.language,
    }
}

/// DanyWhere: what DanyWhere reads of what a loaded model can do. The
/// engine supervisor settles it with the catalog afterwards.
fn capabilities(reported: transcribe_cpp::Capabilities) -> own::Capabilities {
    own::Capabilities {
        languages: reported.languages,
        supports_translate: reported.supports_translate,
        supports_streaming: reported.supports_streaming,
        supports_language_detect: reported.supports_language_detect,
    }
}

/// DanyWhere: where a stream stands, field for field.
fn stream_update(update: transcribe_cpp::StreamUpdate) -> own::StreamUpdate {
    own::StreamUpdate {
        result_changed: update.result_changed,
        is_final: update.is_final,
        revision: update.revision,
        input_received_ms: update.input_received_ms,
        audio_committed_ms: update.audio_committed_ms,
        buffered_ms: update.buffered_ms,
        committed_changed: update.committed_changed,
        tentative_changed: update.tentative_changed,
    }
}

/// DanyWhere: a stream's text, field for field.
fn stream_text(text: transcribe_cpp::StreamText) -> own::StreamText {
    own::StreamText {
        full: text.full,
        committed: text.committed,
        tentative: text.tentative,
    }
}

/// DanyWhere: a compute device as the parent learns of it, with the stable
/// key a choice of it is stored under ([`device_key`]).
fn device_info(device: &transcribe_cpp::Device) -> DeviceInfo {
    DeviceInfo {
        name: device.name.clone(),
        description: device.description.clone(),
        kind: device.kind.clone(),
        device_type: match device.device_type {
            DeviceType::Cpu => own::DeviceType::Cpu,
            DeviceType::Gpu => own::DeviceType::Gpu,
            DeviceType::Igpu => own::DeviceType::Igpu,
            DeviceType::Accel => own::DeviceType::Accel,
            DeviceType::Unknown => own::DeviceType::Unknown,
        },
        device_id: device.device_id.clone(),
        memory_total: device.memory_total,
        index: device.index,
        key: device_key(&device.kind, device.device_id.as_deref(), &device.name),
    }
}

/// Debug-build fault injection for exercising crash/hang recovery:
/// `DANYWHERE_WORKER_FAULT=<abort|segv|hang|backend>@<init|list|load|run|feed|finalize>`
/// (`abort` is what `GGML_ASSERT` ends in, `segv` a real invalid memory write,
/// `backend` a backend error such as a lost device, which returns true so the
/// caller answers with it; only at `run`, `feed` and `finalize`)
/// (`init` is backend registration, before the hello). With `DANYWHERE_WORKER_FAULT_ONCE=<marker
/// path>` it fires only in the first worker to reach that stage (the marker
/// file records that it fired). With `DANYWHERE_WORKER_FAULT_GPU_ONLY=1` it fires
/// only on a GPU (backend init and device listing count as GPU work unless
/// the worker is CPU-only), so recovery on CPU can succeed.
#[cfg(debug_assertions)]
fn inject_fault(stage: &str, on_gpu: bool) -> bool {
    let Some(spec) = danywhere_core::env_vars::env_var("DANYWHERE_WORKER_FAULT") else {
        return false;
    };
    let Some((kind, at)) = spec.split_once('@') else {
        return false;
    };
    if at != stage {
        return false;
    }
    if !on_gpu && danywhere_core::env_vars::env_var_os("DANYWHERE_WORKER_FAULT_GPU_ONLY").is_some()
    {
        return false;
    }
    if let Some(marker) = danywhere_core::env_vars::env_var_os("DANYWHERE_WORKER_FAULT_ONCE") {
        if std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
            .is_err()
        {
            return false;
        }
    }
    eprintln!("injected fault: {kind} at {stage}");
    match kind {
        "abort" => std::process::abort(),
        // SAFETY: deliberately crash the worker with a real invalid memory
        // write, as a faulting driver does: SIGSEGV on Unix, an access
        // violation on Windows (where raising SIGSEGV only exits with code
        // 3). On Unix, restore the default disposition first so Rust's
        // stack-overflow handler doesn't get involved.
        "segv" => unsafe {
            #[cfg(unix)]
            libc::signal(libc::SIGSEGV, libc::SIG_DFL);
            std::ptr::write_volatile(std::ptr::null_mut::<u32>(), 1);
            false
        },
        "hang" => loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        },
        "backend" => true,
        _ => false,
    }
}

#[cfg(not(debug_assertions))]
fn inject_fault(_stage: &str, _on_gpu: bool) -> bool {
    false
}

/// Logs go to stderr as `\x01LEVEL\ttarget\tmessage` lines; the parent
/// re-logs them at the same level.
struct StderrLogger;

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = record.args().to_string();
        let mut stderr = io::stderr().lock();
        for line in message.lines() {
            let _ = writeln!(
                stderr,
                "{LOG_LINE_PREFIX}{}\t{}\t{}",
                record.level(),
                record.target(),
                line
            );
        }
    }

    fn flush(&self) {
        let _ = io::stderr().flush();
    }
}

fn init_logger() {
    static LOGGER: StderrLogger = StderrLogger;
    let level = danywhere_core::env_vars::env_var(LOG_LEVEL_ENV)
        .and_then(|v| v.parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::Info);
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(level);
    }
}

/// SIGUSR2 toggles transcription in the app (and WebKitGTK uses SIGUSR1).
/// Aimed at Handy by name, e.g. the README's `pkill -USR2 -n handy`, one
/// can reach this worker instead, and its default action would kill it.
#[cfg(unix)]
fn ignore_app_signals() {
    // SAFETY: setting a signal's disposition to SIG_IGN has no preconditions.
    unsafe {
        libc::signal(libc::SIGUSR1, libc::SIG_IGN);
        libc::signal(libc::SIGUSR2, libc::SIG_IGN);
    }
}

/// Started from /proc/self/exe, the kernel names this process "exe". Name it
/// as Handy's, but not `handy`: `pkill`/`killall` match names case-sensitively,
/// so `pkill -USR2 -n handy` keeps reaching the app, never this newer process.
#[cfg(target_os = "linux")]
fn set_process_name() {
    // SAFETY: PR_SET_NAME copies a NUL-terminated name of up to 16 bytes.
    unsafe {
        libc::prctl(libc::PR_SET_NAME, c"Handy-worker".as_ptr());
    }
}

#[cfg(unix)]
fn take_stdout_for_protocol() -> io::Result<File> {
    use std::os::fd::FromRawFd;
    // SAFETY: plain fd duplication; the new fd is owned by the returned File.
    unsafe {
        let fd = libc::dup(libc::STDOUT_FILENO);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd))
    }
}

#[cfg(windows)]
fn take_stdout_for_protocol() -> io::Result<File> {
    use std::os::windows::io::FromRawHandle;
    // Native code writes through the CRT's fd 1, so redirect that one. The
    // protocol uses the OS handle behind a CRT duplicate of the original.
    // SAFETY: CRT fd duplication; the duplicate's handle is owned by the File
    // for the rest of the process.
    unsafe {
        let fd = libc::dup(1);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        let handle = libc::get_osfhandle(fd);
        if handle == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(handle as _))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(text: &str) -> Option<Box<Transcript>> {
        Some(Box::new(Transcript {
            text: text.to_string(),
            ..Default::default()
        }))
    }

    /// What `response` hands the parent as text, and why it ends early.
    fn cut_text(response: &Response) -> Option<(&str, CutShort)> {
        match response {
            Response::CutShort { transcript, cut } => Some((transcript.text.as_str(), *cut)),
            _ => None,
        }
    }

    #[test]
    fn a_run_stopped_on_repetition_answers_with_the_text_before_it() {
        let response = run_response(Err(transcribe_cpp::Error::OutputRepetition {
            message: "run: output repetition".to_string(),
            partial: decoded("Hello there, this is a test."),
        }));
        assert_eq!(
            cut_text(&response),
            Some(("Hello there, this is a test.", CutShort::Repetition)),
            "{response:?}"
        );
    }

    #[test]
    fn a_run_at_its_limit_answers_with_the_text_up_to_it() {
        let response = run_response(Err(transcribe_cpp::Error::OutputTruncated {
            message: "run: output truncated".to_string(),
            partial: decoded("Hello there"),
        }));
        assert_eq!(
            cut_text(&response),
            Some(("Hello there", CutShort::Limit)),
            "{response:?}"
        );
    }

    #[test]
    fn a_cut_without_text_or_any_other_failure_stays_an_error() {
        let without_text = run_response(Err(transcribe_cpp::Error::OutputRepetition {
            message: "run: output repetition".to_string(),
            partial: None,
        }));
        assert!(
            matches!(without_text, Response::Error(_)),
            "{without_text:?}"
        );
        // A cancel kills the worker; its partial text never counts.
        let aborted = run_response(Err(transcribe_cpp::Error::Aborted {
            message: "run: aborted".to_string(),
            partial: decoded("Hello"),
        }));
        assert!(matches!(aborted, Response::Error(_)), "{aborted:?}");
        let backend = run_response(Err(transcribe_cpp::Error::Backend(
            "device lost".to_string(),
        )));
        assert!(matches!(backend, Response::BackendError(_)), "{backend:?}");
    }

    #[test]
    fn a_whole_run_answers_with_its_transcript() {
        let response = run_response(Ok(Transcript {
            text: "Hello".to_string(),
            ..Default::default()
        }));
        assert!(
            matches!(&response, Response::Transcript(t) if t.text == "Hello"),
            "{response:?}"
        );
    }

    #[test]
    fn a_default_run_reaches_transcribe_cpp_as_its_default_run() {
        assert_eq!(
            run_options(&own::RunOptions::default()),
            transcribe_cpp::RunOptions::default()
        );
    }

    #[test]
    fn a_run_reaches_transcribe_cpp_with_what_danywhere_set_and_its_defaults() {
        let run = own::RunOptions {
            task: own::Task::Translate,
            language: Some("es".to_string()),
            target_language: Some("en".to_string()),
            vocabulary: vec!["Jira".to_string(), "Confluence".to_string()],
        };
        assert_eq!(
            run_options(&run),
            transcribe_cpp::RunOptions {
                task: transcribe_cpp::Task::Translate,
                language: Some("es".to_string()),
                target_language: Some("en".to_string()),
                vocabulary: vec!["Jira".to_string(), "Confluence".to_string()],
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_transcript_keeps_its_text_and_detected_language() {
        let whole = Transcript {
            text: "Guten Tag".to_string(),
            raw_text: "guten tag".to_string(),
            language: Some("de".to_string()),
            ..Default::default()
        };
        assert_eq!(
            transcript(whole),
            own::Transcript {
                text: "Guten Tag".to_string(),
                language: Some("de".to_string()),
            }
        );
    }

    #[test]
    fn capabilities_keep_what_the_transcription_reads() {
        let reported = transcribe_cpp::Capabilities {
            native_sample_rate: 16_000,
            languages: vec!["de".into(), "en".into()],
            translate_target_languages: vec!["en".into()],
            max_timestamp_kind: Default::default(),
            supports_language_detect: true,
            supports_translate: true,
            supports_streaming: false,
            supports_spec_decode: true,
            max_audio_ms: 30_000,
        };
        assert_eq!(
            capabilities(reported),
            own::Capabilities {
                languages: vec!["de".into(), "en".into()],
                supports_translate: true,
                supports_streaming: false,
                supports_language_detect: true,
            }
        );
    }

    #[test]
    fn where_a_model_loads_maps_to_transcribe_cpps_backend() {
        assert_eq!(backend(own::Accelerator::Auto), Backend::Auto);
        assert_eq!(backend(own::Accelerator::Cpu), Backend::Cpu);
    }

    #[test]
    fn a_stream_keeps_its_place_and_text_field_for_field() {
        let update = transcribe_cpp::StreamUpdate {
            result_changed: true,
            is_final: false,
            revision: 7,
            input_received_ms: 3_200,
            audio_committed_ms: 2_400,
            buffered_ms: 320,
            committed_changed: true,
            tentative_changed: false,
        };
        assert_eq!(
            stream_update(update),
            own::StreamUpdate {
                result_changed: true,
                is_final: false,
                revision: 7,
                input_received_ms: 3_200,
                audio_committed_ms: 2_400,
                buffered_ms: 320,
                committed_changed: true,
                tentative_changed: false,
            }
        );
        let text = transcribe_cpp::StreamText {
            full: "Hallo Welt".to_string(),
            committed: "Hallo ".to_string(),
            tentative: "Welt".to_string(),
        };
        assert_eq!(
            stream_text(text),
            own::StreamText {
                full: "Hallo Welt".to_string(),
                committed: "Hallo ".to_string(),
                tentative: "Welt".to_string(),
            }
        );
    }

    #[test]
    fn a_cut_short_run_crosses_the_pipe_with_its_text_and_reason() {
        let mut frame = Vec::new();
        write_message(
            &mut frame,
            &Response::CutShort {
                transcript: own::Transcript {
                    text: "Hello".to_string(),
                    ..Default::default()
                },
                cut: CutShort::Repetition,
            },
            None,
        )
        .unwrap();
        let (response, _): (Response, Vec<f32>) =
            read_message(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(cut_text(&response), Some(("Hello", CutShort::Repetition)));
    }
}

//! DanyWhere: the helper process `danywhere-live-host` as a speech engine,
//! for streams (`danywhere_core::speech_engine`) and for whole recordings
//! (`danywhere_core::recognition`). The helper holds a speech model with
//! Sharplight; this module runs the process and speaks its protocol, which
//! the head of `src-live-host/Program.cs` describes and which follows the
//! transcription worker's contract:
//!
//! - to its standard input, binary frames: one byte tag, the payload's
//!   length as a little-endian `i32`, the payload. `L` loads a model (a JSON
//!   object with its path and its compute device; `"live": false` in it
//!   leaves out the live path's warm-up, for a model that only runs whole
//!   recordings, and `"update_ms"` sets its streams' update interval),
//!   `B` begins a stream (a JSON object with its language), `A`
//!   carries audio (little-endian `f32` samples, 16 kHz mono), `X` drops the
//!   stream, `E` ends it once the helper has decoded all its audio (sent
//!   only to warm the model up again, [`SpeechEngine::rewarm`]), `R` runs a
//!   whole recording (the length of a JSON object as a little-endian `i32`,
//!   the object with the run's number and its language, then the
//!   recording's samples like `A`'s), `I` identifies a recording's
//!   spoken language with the identifier the process loaded (laid out like
//!   `R`, the object with the request's number alone);
//! - from its standard output, one JSON object per line: `hello`, `loaded`,
//!   `begun`, `update` (confirmed or tentative text of a stream), `end`,
//!   `cancelled`, `transcript` (a whole recording's text, with its run's
//!   number), `language` (every language of the identifier with its
//!   probability, with the request's number), `error` (of the helper, of a
//!   request, of a stream or of a run).
//!
//! [`HostEngine`] starts the process with the first model it is asked to
//! load and keeps it until it is told to let the model go, the app ends or
//! the helper does; one that ended is started again by the next load. The
//! helper ends by itself when its standard input closes, so it never
//! outlives the app.
//!
//! One engine holds one model, for streams ([`SpeechEngine`]) or for whole
//! recordings (`danywhere_core::recognition::RunEngine`); the app keeps an
//! engine for each. A stream never waits for the helper. A whole recording
//! does, for `loaded` and for its `transcript`: every process has its
//! `Answers`, which the thread that reads its output fills and which wake
//! whoever waits (a `Condvar`). A load or a run waits on its process's
//! answers alone, holding none of the engine's locks, so that a cancel never
//! waits for it: until its answer is there, the engine ends the process (a
//! cancel, the model let go), the process ends by itself or the limit
//! passes. A process that failed, hung or ended by itself is ended and
//! counts as one failure, whoever notices it first.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use danywhere_core::helper_rescue::{hung_when_cancelled_after, Rest, FAILURES_BEFORE_A_REST};
use danywhere_core::recognition::{LoadRequest, Loaded, RunRequest, RunText};
use danywhere_core::speech_engine::{
    Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate,
};
use log::{debug, info, warn};

mod language;
// DanyWhere: a stream's end with its text (`SpeechStream::finish`), and a
// stream on the model for whole recordings (`RunEngine::begin_stream`).
mod stream;
mod whole;

pub use language::{identify_payload, TAG_IDENTIFY};

/// The rate of the audio the helper is sent: what the recorder hands out.
const SAMPLE_RATE: f64 = 16_000.0;

/// The protocol this module speaks; the helper names its own in `hello`.
pub const PROTOCOL: u64 = 1;

/// How many starts, loads or runs in a row may fail before the engine says
/// it keeps failing ([`SpeechEngine::failing`]) and rests for a while
/// (`danywhere_core::helper_rescue::Rest`).
pub const FAILURES_BEFORE_GIVING_UP: u32 = FAILURES_BEFORE_A_REST;

/// Loads a model; the payload is a JSON object with its path.
pub const TAG_LOAD: u8 = b'L';
/// Begins a stream; the payload is a JSON object with its language.
pub const TAG_BEGIN: u8 = b'B';
/// Audio of the running stream.
pub const TAG_AUDIO: u8 = b'A';
/// Ends the running stream: the helper decodes all it was sent, then says
/// `end`.
pub const TAG_END: u8 = b'E';
/// Drops the running stream without confirming the rest.
pub const TAG_RESET: u8 = b'X';
/// Runs a whole recording; the payload is the length of a JSON object, the
/// object with the run's number and its language, and the samples.
pub const TAG_RUN: u8 = b'R';

/// The samples of silence a rewarm sends ([`SpeechEngine::rewarm`]): one
/// second, as the helper warms its live path up after loading.
pub const REWARM_SAMPLES: usize = 16_000;

/// One frame for the helper's standard input.
pub fn encode_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.push(tag);
    // The helper reads the length as an `i32`; a frame is a few kilobytes.
    frame.extend_from_slice(&(payload.len() as i32).to_le_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// `pcm` as an audio frame's payload.
pub fn audio_payload(pcm: &[f32]) -> Vec<u8> {
    pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect()
}

/// A load frame's payload: `model`, on the compute device the helper picks
/// (its system's GPU, else the CPU).
pub fn load_payload(model: &Path) -> Vec<u8> {
    stream_load_payload(model, false)
}

/// A load frame's payload for streams: `model`, on the CPU when `cpu` says
/// so (the application's setting, `speech_devices::helper_on_cpu`) and else
/// on the compute device the helper picks.
pub fn stream_load_payload(model: &Path, cpu: bool) -> Vec<u8> {
    let provider = if cpu { "cpu" } else { "auto" };
    serde_json::json!({ "model": model.to_string_lossy(), "provider": provider })
        .to_string()
        .into_bytes()
}

/// A load frame's payload for a model that runs whole recordings:
/// `request`'s model, on the CPU when it says so and else on the compute
/// device the helper picks, without the live path, which only a stream
/// needs, unless the request asks for it (a model whose own stream writes
/// the text, `LoadRequest::live`). DanyWhere: with the live path, the update
/// interval of the model's streams where the core's rule names one other
/// than the helper's (`danywhere_core::recognition::own_stream_update_ms`,
/// the model known by its file, `speech_prepare::own_files::model_of`).
pub fn run_load_payload(request: &LoadRequest) -> Vec<u8> {
    let provider = if request.cpu_only { "cpu" } else { "auto" };
    let mut load = serde_json::json!({
        "model": request.model.to_string_lossy(),
        "provider": provider,
        "live": request.live,
    });
    let update_ms = if request.live {
        danywhere_core::recognition::own_stream_update_ms(
            crate::speech_prepare::own_files::model_of(&request.model),
        )
    } else {
        None
    };
    if let Some(update_ms) = update_ms {
        load["update_ms"] = update_ms.into();
    }
    load.to_string().into_bytes()
}

/// A begin frame's payload: the stream's language, when it has one.
pub fn begin_payload(request: &StreamRequest) -> Vec<u8> {
    match &request.language {
        Some(language) => serde_json::json!({ "language": language }),
        None => serde_json::json!({}),
    }
    .to_string()
    .into_bytes()
}

/// A run frame's payload: the length of its JSON object as a little-endian
/// `i32`, the object, then `pcm` like an audio frame's. The object has the
/// run's number, which a process counts from 1, and only what the run asks
/// for beside it, so that a helper from before these wishes reads the
/// request it always read: the recording's language, the word lists' terms
/// as a list (the helper makes the model's prompt of them), `translate` and
/// `retry` (a second try at what looks failed).
pub fn run_payload(run: u64, request: &RunRequest, pcm: &[f32]) -> Vec<u8> {
    let mut asked = serde_json::Map::new();
    asked.insert("run".to_string(), run.into());
    if let Some(language) = &request.language {
        asked.insert("language".to_string(), language.as_str().into());
    }
    if !request.vocabulary.is_empty() {
        asked.insert("vocabulary".to_string(), request.vocabulary.clone().into());
    }
    if request.translate {
        asked.insert("translate".to_string(), true.into());
    }
    if request.retry_failed {
        asked.insert("retry".to_string(), true.into());
    }
    let head = serde_json::Value::Object(asked).to_string().into_bytes();
    let mut payload = Vec::with_capacity(4 + head.len() + pcm.len() * 4);
    // The helper reads the length as an `i32`; the object is a few bytes.
    payload.extend_from_slice(&(head.len() as i32).to_le_bytes());
    payload.extend_from_slice(&head);
    payload.extend(pcm.iter().flat_map(|sample| sample.to_le_bytes()));
    payload
}

/// One line of the helper's standard output, as far as the app reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// The process runs.
    Hello { protocol: u64, sharplight: String },
    /// The model is loaded and warm.
    Loaded {
        provider: String,
        device: String,
        load_ms: f64,
        prepare_ms: f64,
        live_ms: f64,
        footprint_mb: f64,
        /// The helper passes a run's word lists on to the model as its
        /// prompt. An older helper says nothing of it, which reads as no.
        vocabulary: bool,
        /// The model translates into English, and the helper passes a
        /// run's wish for it on; an older helper says nothing of it.
        translate: bool,
        /// DanyWhere: the update interval of the model's streams in ms, the
        /// load's own or the process's; an older helper says nothing of it.
        update_ms: Option<f64>,
        /// DanyWhere: the devices the helper tried first and why it didn't
        /// take them, as it says it (a GPU without enough free memory);
        /// empty where it took the first, or says nothing of it.
        passed_over: Vec<String>,
    },
    /// Text of the stream numbered `stream` (the helper counts its streams
    /// from 1).
    Update { stream: u64, update: StreamUpdate },
    /// The text of the whole recording sent as run `run` (the app counts a
    /// process's runs from 1), and the language the model found, when it
    /// reports one.
    Transcript {
        run: u64,
        text: String,
        language: Option<String>,
    },
    /// The spoken language of the recording sent as request `run`: every
    /// language of the identifier the process loaded, with its probability
    /// over all of them, as the helper listed them.
    Language {
        run: u64,
        languages: Vec<(String, f32)>,
    },
    /// The helper, one of its requests (`request`, its tag), one of its
    /// streams or one of its runs failed.
    Error {
        stream: Option<u64>,
        request: Option<String>,
        run: Option<u64>,
        message: String,
    },
    /// The stream numbered `stream` has ended, `ms` after it began in the
    /// helper, with all its audio decoded.
    End { stream: u64, ms: f64 },
    /// An event the app has no use for (`begun`, `cancelled`, or one a
    /// later helper adds).
    Other,
}

/// Reads one line of the helper's standard output; `None` for a line that
/// is no event (no JSON object with an `event`, or an update, a
/// transcript or a language without its values).
pub fn parse_event(line: &str) -> Option<HostEvent> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let number = |key: &str| value.get(key).and_then(|v| v.as_f64()).unwrap_or_default();
    let stream = value.get("stream").and_then(|v| v.as_u64());
    let run = value.get("run").and_then(|v| v.as_u64());
    Some(match value.get("event")?.as_str()? {
        "hello" => HostEvent::Hello {
            protocol: value.get("protocol").and_then(|v| v.as_u64())?,
            sharplight: text("sharplight").unwrap_or_default(),
        },
        "loaded" => HostEvent::Loaded {
            provider: text("provider").unwrap_or_default(),
            device: text("device").unwrap_or_default(),
            load_ms: number("load_ms"),
            prepare_ms: number("prepare_ms"),
            live_ms: number("live_ms"),
            footprint_mb: number("footprint_mb"),
            // Only `true` is a promise: a helper from before these fields
            // says nothing, and gets neither word lists nor a translation.
            vocabulary: value.get("vocabulary").and_then(|v| v.as_bool()) == Some(true),
            translate: value.get("translate").and_then(|v| v.as_bool()) == Some(true),
            update_ms: value.get("update_ms").and_then(|v| v.as_f64()),
            passed_over: value
                .get("passed_over")
                .and_then(|v| v.as_array())
                .map(|devices| {
                    let said = devices.iter().filter_map(|device| device.as_str());
                    said.map(str::to_string).collect()
                })
                .unwrap_or_default(),
        },
        "update" => {
            let shown = text("text")?;
            let update = match value.get("kind")?.as_str()? {
                "final" => StreamUpdate::Final(shown),
                "partial" => StreamUpdate::Partial(shown),
                _ => return None,
            };
            HostEvent::Update {
                stream: stream?,
                update,
            }
        }
        "transcript" => HostEvent::Transcript {
            run: run?,
            // Passed on as it is, its whitespace included.
            text: text("text")?,
            language: text("language").filter(|language| !language.is_empty()),
        },
        "language" => HostEvent::Language {
            run: run?,
            languages: value
                .get("languages")?
                .as_array()?
                .iter()
                .map(|language| {
                    let code = language.get("code")?.as_str()?.to_string();
                    let p = language.get("p")?.as_f64()? as f32;
                    Some((code, p))
                })
                .collect::<Option<Vec<_>>>()?,
        },
        "error" => HostEvent::Error {
            stream,
            request: text("request"),
            run,
            message: text("message").unwrap_or_default(),
        },
        "end" => match stream {
            Some(stream) => HostEvent::End {
                stream,
                ms: number("ms"),
            },
            None => HostEvent::Other,
        },
        _ => HostEvent::Other,
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// DanyWhere: what the log's line for a loaded model says of its streams'
/// update interval (`HostEvent::Loaded::update_ms`), so that a run shows
/// it; nothing for a helper that doesn't say.
fn update_note(update_ms: Option<f64>) -> String {
    update_ms
        .map(|ms| format!(", its streams update every {ms:.0} ms"))
        .unwrap_or_default()
}

/// DanyWhere: what the log's line for a loaded model says of the devices the
/// helper passed over (`HostEvent::Loaded::passed_over`), so that a model on
/// the CPU says why; nothing where it took the first.
fn passed_over_note(passed_over: &[String]) -> String {
    if passed_over.is_empty() {
        String::new()
    } else {
        format!("; not on {}", passed_over.join("; not on "))
    }
}

/// A moment of a stream: the audio fed until then and the time since the
/// stream began.
#[derive(Clone, Copy)]
struct Mark {
    audio_s: f64,
    wall_s: f64,
}

/// What a stream's log line tells of it: how soon its first words showed.
#[derive(Default)]
struct Marks {
    begun: Option<Instant>,
    updates: u32,
    first_text: Option<Mark>,
    first_confirmed: Option<Mark>,
}

impl Marks {
    /// Notes `update`: the first text of any kind and the first confirmed
    /// one, each with the audio fed until now (`fed_s`).
    fn note(&mut self, update: &StreamUpdate, fed_s: f64) {
        self.updates += 1;
        let (text, confirmed) = match update {
            StreamUpdate::Final(text) => (text, true),
            StreamUpdate::Partial(text) => (text, false),
        };
        if text.trim().is_empty() {
            return;
        }
        let now = Mark {
            audio_s: fed_s,
            wall_s: self
                .begun
                .map_or(0.0, |begun| begun.elapsed().as_secs_f64()),
        };
        if self.first_text.is_none() {
            self.first_text = Some(now);
        }
        if confirmed && self.first_confirmed.is_none() {
            self.first_confirmed = Some(now);
        }
    }
}

/// The stream whose updates are passed on now.
#[derive(Default)]
struct Current {
    /// The helper process the stream runs in (counted from 1 as they
    /// start) and the stream's number in it. A process counts its streams
    /// from 1, so only both together name a stream.
    process: u64,
    stream: u64,
    /// `None` once the stream has ended: nothing more is passed on.
    sink: Option<StreamSink>,
    /// The samples fed to it, counted without the lock ([`HostStream`]).
    fed: Arc<AtomicU64>,
    marks: Marks,
    /// DanyWhere: told once the stream has ended with all its audio decoded
    /// (`Ok`) or failed (`Err`, the helper's message), for its finish
    /// (`stream.rs`); dropped with its process, so that a finish learns that
    /// no end comes.
    ends: Option<mpsc::Sender<Result<(), String>>>,
}

/// Tells `stream` of helper process `process` that it has ended (`how`),
/// unless that stream is no longer the one running or was told already.
fn end_of(current: &Mutex<Current>, process: u64, stream: u64, how: Result<(), String>) {
    let mut current = lock(current);
    if (current.process, current.stream) == (process, stream) {
        if let Some(ends) = current.ends.take() {
            let _ = ends.send(how);
        }
    }
}

/// The rewarm the helper hasn't said it has finished ([`SpeechEngine::rewarm`]).
struct Rewarming {
    /// The helper process and its stream of silence.
    process: u64,
    stream: u64,
    asked: Instant,
}

/// What the processes told of themselves, for [`SpeechEngine::failing`].
#[derive(Default)]
struct Health {
    /// The loads and runs that failed in a row on the device the helper
    /// takes by itself (its system's GPU where there is one), and the rest
    /// after them.
    own_device: Rest,
    /// The same on the CPU, where it was told to run there. What works there
    /// says nothing of the GPU, and the other way round.
    cpu: Rest,
    /// The process whose load failed or that speaks another protocol: the
    /// next load replaces it.
    broken: u64,
    /// The process the engine ended itself: its end is no failure.
    dismissed: u64,
}

impl Health {
    /// The failures and the rest on the CPU (`on_cpu`) or on the device the
    /// helper takes by itself.
    fn on(&mut self, on_cpu: bool) -> &mut Rest {
        if on_cpu {
            &mut self.cpu
        } else {
            &mut self.own_device
        }
    }

    /// Counts one failure of the process `answers` is of, unless one was
    /// counted for it: whoever notices it first counts it (the thread that
    /// reads its output, a load or a run that waited for it).
    fn count(&mut self, answers: &Answers) {
        if !answers.counted.swap(true, Ordering::Relaxed) {
            self.on(answers.on_cpu).failed(Instant::now());
        }
    }

    /// Counts a process that didn't even start, whatever it was to run on.
    fn count_start(&mut self) {
        let now = Instant::now();
        self.own_device.failed(now);
        self.cpu.failed(now);
    }

    /// Whether the helper rests on the CPU (`on_cpu`) or on the device it
    /// takes by itself.
    fn rests(&self, on_cpu: bool) -> bool {
        let rest = if on_cpu { &self.cpu } else { &self.own_device };
        rest.rests(Instant::now())
    }
}

/// What a helper process answered to the requests that are waited for, and
/// what ended it.
#[derive(Default)]
struct Heard {
    /// Its answer to the load: what the model is loaded on, or why it
    /// isn't. It stays: a later load of the same model finds it.
    loaded: Option<Result<Loaded, String>>,
    /// Its answer to a run, until the run takes it.
    run: Option<RunAnswer>,
    /// Its answer to a request for the spoken language, until the request
    /// takes it.
    language: Option<language::LanguageAnswer>,
    /// A cancel ended the process to stop its run.
    cancelled: bool,
    /// The engine ended the process to let its model go.
    let_go: bool,
    /// Its output closed: it ended.
    ended: bool,
}

/// A helper's answer to a run.
struct RunAnswer {
    /// The run it names. An error names none when the helper couldn't read
    /// the run's number; it is the waiting run's all the same, since a
    /// process runs one recording at a time.
    run: Option<u64>,
    /// The recording's text, or the helper's message.
    result: Result<RunText, String>,
}

/// One helper process as those see it who wait for its answers. The thread
/// that reads the process's output notes them here ([`read_events`]); a load
/// or a run of a whole recording waits here, holding none of the engine's
/// locks.
#[derive(Default)]
struct Answers {
    /// The process was started for whole recordings. Its load clears no
    /// failures then, only a run that succeeds does: a run that fails ends
    /// its process and the next one loads the model again, so two runs that
    /// fail in a row would never count as such.
    whole: bool,
    /// The process was told to run on the CPU.
    on_cpu: bool,
    /// A failure of the process is counted ([`Health::count`]).
    counted: AtomicBool,
    heard: Mutex<Heard>,
    changed: Condvar,
}

impl Answers {
    /// Changes what is known of the process and wakes whoever waits for it.
    fn note<T>(&self, change: impl FnOnce(&mut Heard) -> T) -> T {
        let mut heard = lock(&self.heard);
        let result = change(&mut heard);
        drop(heard);
        self.changed.notify_all();
        result
    }

    /// Notes the process's answer to its load. The first one stays: a
    /// helper that speaks another protocol isn't used, whatever it loads.
    fn loaded(&self, answer: Result<Loaded, String>) {
        self.note(|heard| {
            if heard.loaded.is_none() {
                heard.loaded = Some(answer);
            }
        });
    }
}

/// Passes `update` of `stream` in helper process `process` on, unless that
/// stream is no longer the one running.
fn pass_on(current: &Mutex<Current>, process: u64, stream: u64, update: StreamUpdate) {
    let mut current = lock(current);
    if (current.process, current.stream) != (process, stream) || current.sink.is_none() {
        return;
    }
    let fed_s = current.fed.load(Ordering::Relaxed) as f64 / SAMPLE_RATE;
    current.marks.note(&update, fed_s);
    // Under the lock: a stream that ends waits for an update on its way,
    // and nothing is passed on after it.
    if let Some(sink) = &current.sink {
        sink(update);
    }
}

/// Writes the queued frames to the helper's standard input, until the
/// queue's senders are gone or the helper's input is.
fn write_frames(mut input: ChildStdin, queued: mpsc::Receiver<Vec<u8>>) {
    for frame in queued {
        if let Err(error) = input.write_all(&frame).and_then(|()| input.flush()) {
            debug!("speech host: its input closed ({error})");
            return;
        }
    }
}

/// Reads helper process `process`'s standard output until it closes: passes
/// its updates on, notes in `answers` what a load or a run waits for, keeps
/// `health`, notes the end of a rewarm and logs the rest.
fn read_events(
    output: impl BufRead,
    process: u64,
    current: &Mutex<Current>,
    health: &Mutex<Health>,
    answers: &Answers,
    rewarming: &Mutex<Option<Rewarming>>,
) {
    let mut loaded = false;
    for line in output.lines().map_while(Result::ok) {
        match parse_event(&line) {
            Some(HostEvent::Hello {
                protocol,
                sharplight,
            }) => {
                if protocol == PROTOCOL {
                    info!("Speech host: process {process} runs (Sharplight {sharplight})");
                } else {
                    warn!(
                        "Speech host: process {process} speaks protocol {protocol}, the app \
                         {PROTOCOL}; not using it"
                    );
                    {
                        let mut health = lock(health);
                        health.broken = process;
                        health.count(answers);
                    }
                    answers.loaded(Err(format!(
                        "it speaks protocol {protocol}, the app {PROTOCOL}"
                    )));
                }
            }
            Some(HostEvent::Loaded {
                provider,
                device,
                load_ms,
                prepare_ms,
                live_ms,
                footprint_mb,
                vocabulary,
                translate,
                update_ms,
                passed_over,
            }) => {
                loaded = true;
                if !answers.whole {
                    lock(health).on(answers.on_cpu).worked();
                }
                info!(
                    "Speech host: process {process} is ready on {provider} ({device}): model \
                     loaded in {load_ms:.0} ms, warmed up in {prepare_ms:.0} ms, its live path \
                     in {live_ms:.0} ms, footprint {footprint_mb:.0} MB{}{}",
                    update_note(update_ms),
                    passed_over_note(&passed_over)
                );
                answers.loaded(Ok(Loaded {
                    provider,
                    device,
                    takes_vocabulary: vocabulary,
                    translates: translate,
                    needs_language: false,
                }));
            }
            Some(HostEvent::Update { stream, update }) => {
                pass_on(current, process, stream, update);
            }
            Some(HostEvent::Language { run, languages }) => {
                answers.note(|heard| {
                    heard.language = Some(language::LanguageAnswer {
                        request: Some(run),
                        result: Ok(languages),
                    });
                });
            }
            Some(HostEvent::Transcript {
                run,
                text,
                language,
            }) => {
                answers.note(|heard| {
                    heard.run = Some(RunAnswer {
                        run: Some(run),
                        result: Ok(RunText { text, language }),
                    });
                });
            }
            Some(HostEvent::Error {
                stream,
                request,
                run,
                message,
            }) => {
                if request.as_deref() == Some("L") {
                    warn!("Speech host: process {process} couldn't load its model: {message}");
                    {
                        let mut health = lock(health);
                        health.broken = process;
                        health.count(answers);
                    }
                    answers.loaded(Err(message));
                } else if request.as_deref() == Some("R") {
                    // Counted by the run that waits for it, which ends the
                    // process too.
                    warn!("Speech host: process {process} failed a run: {message}");
                    answers.note(|heard| {
                        heard.run = Some(RunAnswer {
                            run,
                            result: Err(message),
                        });
                    });
                } else if request.as_deref() == Some("I") {
                    // Counted by the request that waits for it, as a run's.
                    warn!(
                        "Speech host: process {process} couldn't identify a spoken language: \
                         {message}"
                    );
                    answers.note(|heard| {
                        heard.language = Some(language::LanguageAnswer {
                            request: run,
                            result: Err(message),
                        });
                    });
                } else if let Some(stream) = stream {
                    warn!("speech host: stream {stream} failed: {message}");
                    end_of(current, process, stream, Err(message));
                } else {
                    warn!("speech host: {message}");
                }
            }
            Some(HostEvent::End { stream, ms }) => {
                let ended = lock(rewarming)
                    .take_if(|rewarm| (rewarm.process, rewarm.stream) == (process, stream));
                if let Some(rewarm) = ended {
                    info!(
                        "Speech host: the model of process {process} is warm again {:.2} s after \
                         it was asked (its stream {stream} took the helper {ms:.0} ms)",
                        rewarm.asked.elapsed().as_secs_f64()
                    );
                }
                end_of(current, process, stream, Ok(()));
            }
            Some(HostEvent::Other) => {}
            // DanyWhere: an event's line may carry a text: never its words
            // (`log_without_words`).
            None => debug!(
                "speech host: a line that is no event: {}",
                danywhere_core::log_without_words::words_left_out(&line)
            ),
        }
    }
    debug!("speech host: process {process} closed its output");
    let on_purpose = answers.note(|heard| {
        heard.ended = true;
        heard.cancelled || heard.let_go
    });
    // A stream of it that hasn't ended never will. Told after the process's
    // end is noted, which says whether that was a failure (`stream.rs`).
    {
        let mut current = lock(current);
        if current.process == process {
            current.ends = None;
        }
    }
    // A rewarm it never finished is over with it.
    lock(rewarming).take_if(|rewarm| rewarm.process == process);
    // A process that ended before it ever held a model failed to start,
    // unless the engine ended it itself.
    let mut health = lock(health);
    if !loaded && !on_purpose && health.dismissed != process {
        health.count(answers);
    }
}

/// A helper process and what feeds it.
struct Running {
    child: Child,
    /// Frames for its standard input. A thread of their own writes them, so
    /// that feeding never waits for the helper; the thread ends, and with
    /// it the helper's input, once every sender is gone.
    frames: mpsc::Sender<Vec<u8>>,
    /// Which helper process this is, counted from 1.
    process: u64,
    /// The model it was told to load.
    model: PathBuf,
    /// The streams begun in it.
    streams: u64,
    /// The whole recordings sent to it.
    runs: u64,
    /// What it was told to load its model with for whole recordings;
    /// `None` when it loaded it for streams.
    request: Option<LoadRequest>,
    /// Its answers to a load and to a run, for those who wait for them.
    answers: Arc<Answers>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Nothing to say goodbye to: the helper only reads its model, and
        // a stream dropped with it had no text to keep.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Host {
    /// The helper processes started so far.
    started: u64,
    running: Option<Running>,
    /// What the model for whole recordings was loaded with: a run that finds
    /// its process gone (a cancel ended it, or it ended by itself) starts
    /// it again with this. `None` until such a model is loaded, and once it
    /// is let go or its load failed.
    remembered: Option<Remembered>,
    /// The process the run in progress waits for, from the run's call to
    /// its return: what a cancel ends. `None` while no run is in progress.
    run_waits_for: Option<u64>,
}

/// A load of the model for whole recordings, kept for the run that has to
/// repeat it.
#[derive(Clone)]
struct Remembered {
    request: LoadRequest,
    /// How long the load was given. Loading the model again gets the same:
    /// whoever asked for the load knew how long this model may take.
    limit: Duration,
}

/// The speech engine in the helper process `danywhere-live-host`: for
/// streams as a [`SpeechEngine`], for whole recordings as a
/// `danywhere_core::recognition::RunEngine`.
pub struct HostEngine {
    executable: PathBuf,
    /// Where the helper's Sharplight keeps what it compiled
    /// (`SHARPLIGHT_HOME`); `None` leaves it to Sharplight.
    home: Option<PathBuf>,
    host: Mutex<Host>,
    current: Arc<Mutex<Current>>,
    health: Arc<Mutex<Health>>,
    rewarming: Arc<Mutex<Option<Rewarming>>>,
    /// Whether a load for streams asks the helper for the CPU, asked at each
    /// load; `None`: never.
    streams_on_cpu: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    /// How long a run must have gone for its cancel to count as a hang
    /// (`danywhere_core::helper_rescue::hung_when_cancelled_after`); only a
    /// test sets another.
    hung_when_cancelled_after: fn(bool, usize) -> Duration,
}

impl HostEngine {
    /// The engine that runs `executable`, with `home` as its Sharplight's
    /// folder. Nothing starts before the first load.
    pub fn new(executable: PathBuf, home: Option<PathBuf>) -> Self {
        Self {
            executable,
            home,
            host: Mutex::default(),
            current: Arc::default(),
            health: Arc::default(),
            rewarming: Arc::default(),
            streams_on_cpu: None,
            hung_when_cancelled_after,
        }
    }

    /// The same engine, whose loads for streams ask the helper for the CPU
    /// whenever `cpu` says so at the load: the application's setting, which
    /// a load for whole recordings follows too (`LoadRequest::cpu_only`).
    pub fn streams_on_cpu_when(mut self, cpu: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.streams_on_cpu = Some(Box::new(cpu));
        self
    }

    /// Starts helper process `process`, with the threads that write its
    /// frames and read its answers and its complaints, and tells it to load
    /// `model`: for streams, or for whole recordings as `whole` says.
    /// Doesn't wait for the model: frames wait in the pipe until the helper
    /// has loaded it.
    fn start(&self, process: u64, model: &Path, whole: Option<&LoadRequest>) -> Option<Running> {
        let mut command = Command::new(&self.executable);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(home) = &self.home {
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
                warn!(
                    "Speech host: couldn't start {}: {error}",
                    self.executable.display()
                );
                return None;
            }
        };
        let (Some(input), Some(output), Some(complaints)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            warn!("Speech host: the helper process came without its pipes");
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        let (frames, queued) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || write_frames(input, queued));
        let current = Arc::clone(&self.current);
        let health = Arc::clone(&self.health);
        let on_cpu = match whole {
            Some(request) => request.cpu_only,
            None => self.streams_run_on_cpu(),
        };
        let answers = Arc::new(Answers {
            whole: whole.is_some(),
            on_cpu,
            ..Answers::default()
        });
        let noted = Arc::clone(&answers);
        let rewarming = Arc::clone(&self.rewarming);
        thread::spawn(move || {
            read_events(
                BufReader::new(output),
                process,
                &current,
                &health,
                &noted,
                &rewarming,
            )
        });
        thread::spawn(move || {
            for line in BufReader::new(complaints).lines().map_while(Result::ok) {
                warn!("speech host: {line}");
            }
        });
        info!(
            "Speech host: started process {process} ({}) with {}",
            self.executable.display(),
            model.display()
        );
        let load = match whole {
            Some(request) => run_load_payload(request),
            None => stream_load_payload(model, on_cpu),
        };
        let _ = frames.send(encode_frame(TAG_LOAD, &load));
        Some(Running {
            child,
            frames,
            process,
            model: model.to_path_buf(),
            streams: 0,
            runs: 0,
            request: whole.cloned(),
            answers,
        })
    }

    /// Whether a load for streams asks the helper for the CPU now.
    fn streams_run_on_cpu(&self) -> bool {
        self.streams_on_cpu.as_ref().is_some_and(|cpu| cpu())
    }

    /// Ends the running process, if any, as one the engine ended itself.
    fn dismiss(&self, host: &mut Host) {
        if let Some(running) = host.running.take() {
            lock(&self.health).dismissed = running.process;
            lock(&self.current).sink = None;
            // Whoever waits for its answer learns that none comes.
            running.answers.note(|heard| heard.let_go = true);
            drop(running);
        }
    }
}

impl SpeechEngine for HostEngine {
    fn load(&self, model: &Path) -> bool {
        let mut host = lock(&self.host);
        if let Some(running) = host.running.as_mut() {
            // A helper that ends closes its output a moment before the
            // system has the end of its process. Nothing is read from it
            // after that, so it has ended for the engine from then on,
            // whatever the system says of its process yet.
            let ended =
                !matches!(running.child.try_wait(), Ok(None)) || lock(&running.answers.heard).ended;
            let broken = lock(&self.health).broken == running.process;
            if ended || broken {
                // A helper that ended (a crash, a kill) or couldn't load is
                // started again; its end is counted where it is read.
                warn!("Speech host: the helper process ended or failed; starting it again");
                lock(&self.current).sink = None;
                host.running = None;
            } else if running.model != model {
                // One model per process, as in the transcription worker.
                self.dismiss(&mut host);
            }
        }
        if host.running.is_none() {
            host.started += 1;
            let process = host.started;
            match self.start(process, model, None) {
                Some(running) => host.running = Some(running),
                None => {
                    lock(&self.health).count_start();
                    return false;
                }
            }
        }
        true
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        // DanyWhere: in `stream.rs`, which the process for whole recordings
        // begins its streams with too.
        self.begin_in(&mut lock(&self.host), request, updates)
    }

    fn rewarm(&self) -> Rewarm {
        let mut host = lock(&self.host);
        let Some(running) = host.running.as_mut() else {
            return Rewarm::NotLoaded;
        };
        // Under the host's lock no stream begins meanwhile, and one that
        // runs would be dropped by the helper as this one begins.
        if lock(&self.current).sink.is_some() {
            return Rewarm::Streaming;
        }
        let mut rewarming = lock(&self.rewarming);
        if rewarming
            .as_ref()
            .is_some_and(|rewarm| rewarm.process == running.process)
        {
            // The helper hasn't finished the last one yet: that one serves.
            return Rewarm::Asked;
        }
        // The helper counts this stream as it counts every other.
        running.streams += 1;
        let (process, stream) = (running.process, running.streams);
        let frames = [
            encode_frame(TAG_BEGIN, &begin_payload(&StreamRequest::default())),
            encode_frame(TAG_AUDIO, &audio_payload(&[0.0; REWARM_SAMPLES])),
            // Ended, not dropped: the helper decodes the silence before it
            // reads on, so the model has run when the next stream begins.
            encode_frame(TAG_END, &[]),
        ];
        for frame in frames {
            if running.frames.send(frame).is_err() {
                // The writer is gone: the helper's input closed under it.
                warn!("Speech host: the helper process takes no frames");
                host.running = None;
                return Rewarm::NotLoaded;
            }
        }
        *rewarming = Some(Rewarming {
            process,
            stream,
            asked: Instant::now(),
        });
        info!("Speech host: warming the model of process {process} up again (its stream {stream})");
        Rewarm::Asked
    }

    fn unload(&self) {
        let mut host = lock(&self.host);
        if host.running.is_some() {
            info!("Speech host: letting the model go");
        }
        self.dismiss(&mut host);
    }

    fn failing(&self) -> bool {
        lock(&self.health).rests(self.streams_run_on_cpu())
    }
}

/// One stream in the helper.
struct HostStream {
    process: u64,
    stream: u64,
    frames: mpsc::Sender<Vec<u8>>,
    /// The samples fed, read where the first words are noted.
    fed: Arc<AtomicU64>,
    current: Arc<Mutex<Current>>,
    /// DanyWhere: its text so far and how it ended, for its finish
    /// (`stream.rs`).
    text: Arc<Mutex<stream::Collected>>,
    ended: mpsc::Receiver<Result<(), String>>,
    /// The helper has ended the stream itself: nothing drops it.
    finished: bool,
    /// What its process answered and what ended it, and what the engine
    /// knows of its processes: a stream that never ends is a failure of its
    /// process.
    answers: Arc<Answers>,
    health: Arc<Mutex<Health>>,
}

impl SpeechStream for HostStream {
    fn feed(&mut self, pcm: &[f32]) {
        // Queued for the writer, and counted without a lock: a helper that
        // is slow or stuck never holds up the recording.
        let _ = self
            .frames
            .send(encode_frame(TAG_AUDIO, &audio_payload(pcm)));
        self.fed.fetch_add(pcm.len() as u64, Ordering::Relaxed);
    }

    fn finish(mut self: Box<Self>, limit: Duration) -> Option<String> {
        self.finish_within(limit)
    }
}

impl Drop for HostStream {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.frames.send(encode_frame(TAG_RESET, &[]));
        }
        let mut current = lock(&self.current);
        if (current.process, current.stream) != (self.process, self.stream) {
            return;
        }
        current.sink = None;
        let marks = &current.marks;
        let after = |mark: Option<Mark>| match mark {
            Some(mark) => format!(
                "after {:.2} s of audio ({:.2} s after its start)",
                mark.audio_s, mark.wall_s
            ),
            None => "none".to_string(),
        };
        info!(
            "Speech host: stream {} of process {} ended after {:.2} s of audio and {} updates; \
             first text: {}; first confirmed text: {}",
            self.stream,
            self.process,
            self.fed.load(Ordering::Relaxed) as f64 / SAMPLE_RATE,
            marks.updates,
            after(marks.first_text),
            after(marks.first_confirmed)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_its_tag_its_length_and_its_payload() {
        assert_eq!(
            encode_frame(TAG_BEGIN, b"{}"),
            vec![b'B', 2, 0, 0, 0, b'{', b'}']
        );
        assert_eq!(encode_frame(TAG_RESET, &[]), vec![b'X', 0, 0, 0, 0]);
        // The length is little-endian: 0x0102 bytes.
        let frame = encode_frame(TAG_AUDIO, &[7; 258]);
        assert_eq!(frame[..5], [b'A', 2, 1, 0, 0]);
        assert_eq!(frame.len(), 5 + 258);
        assert!(frame[5..].iter().all(|byte| *byte == 7));
    }

    #[test]
    fn audio_goes_out_as_little_endian_floats() {
        assert_eq!(
            audio_payload(&[1.0, -0.5]),
            vec![0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0xbf]
        );
        assert_eq!(audio_payload(&[0.25; 512]).len(), 512 * 4);
        assert!(audio_payload(&[]).is_empty());
    }

    fn json(payload: &[u8]) -> serde_json::Value {
        serde_json::from_slice(payload).expect("a JSON payload")
    }

    #[test]
    fn a_load_for_streams_asks_for_the_cpu_when_the_setting_says_so() {
        let model = "/models/Nemotron \"3.5\".gguf";
        for (cpu, provider) in [(false, "auto"), (true, "cpu")] {
            assert_eq!(
                json(&stream_load_payload(Path::new(model), cpu)),
                serde_json::json!({ "model": model, "provider": provider }),
                "cpu: {cpu}"
            );
        }
    }

    #[test]
    fn a_load_names_the_model_and_leaves_the_device_to_the_helper() {
        let payload = load_payload(Path::new("/models/Nemotron \"3.5\".gguf"));
        assert_eq!(
            json(&payload),
            serde_json::json!({ "model": "/models/Nemotron \"3.5\".gguf", "provider": "auto" })
        );
    }

    #[test]
    fn a_stream_begins_with_its_language_or_without_one() {
        let german = StreamRequest {
            language: Some("de".to_string()),
        };
        assert_eq!(
            json(&begin_payload(&german)),
            serde_json::json!({ "language": "de" })
        );
        // No language: the helper leaves it to the model.
        assert_eq!(
            json(&begin_payload(&StreamRequest::default())),
            serde_json::json!({})
        );
    }

    #[test]
    fn a_hello_names_the_protocol_the_helper_speaks() {
        let line = r#"{"event":"hello","t_ms":3.5,"protocol":1,"sharplight":"0.6.1283-alpha+e0e522e3a3","os":"osx-arm64","update_ms":32}"#;
        assert_eq!(
            parse_event(line),
            Some(HostEvent::Hello {
                protocol: 1,
                sharplight: "0.6.1283-alpha+e0e522e3a3".to_string(),
            })
        );
        // Without its protocol a hello is no event: the app can't tell
        // whether it understands the helper.
        assert_eq!(parse_event(r#"{"event":"hello","sharplight":"x"}"#), None);
    }

    #[test]
    fn a_loaded_line_tells_what_the_helper_loaded_and_on_what() {
        let line = r#"{"event":"loaded","t_ms":1834.5,"sharplight":"0.6.1283-alpha+e0e522e3a3","model":"/m/nemotron.gguf","provider":"metal","device":"Apple M1 Pro","recognizer":"FrameSpeechRecognizer","load_ms":812.5,"prepare_ms":1021,"live_ms":240.5,"footprint_mb":1180.5}"#;
        // The numbers are whole or halves, which a float holds exactly.
        assert_eq!(
            parse_event(line),
            Some(HostEvent::Loaded {
                provider: "metal".to_string(),
                device: "Apple M1 Pro".to_string(),
                load_ms: 812.5,
                prepare_ms: 1021.0,
                live_ms: 240.5,
                footprint_mb: 1180.5,
                // An older helper: it says nothing of word lists or
                // translating, and gets neither.
                vocabulary: false,
                translate: false,
                // Nor of its streams' update interval.
                update_ms: None,
                // Nor of a device it passed over.
                passed_over: Vec::new(),
            })
        );
    }

    #[test]
    fn a_loaded_line_names_its_streams_update_interval_where_the_helper_says_it() {
        let loaded = |more: &str| {
            let line = format!(
                r#"{{"event":"loaded","provider":"metal","device":"Apple M6","recognizer":"FrameSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1{more}}}"#
            );
            match parse_event(&line) {
                Some(HostEvent::Loaded { update_ms, .. }) => update_ms,
                other => panic!("{line}: {other:?}"),
            }
        };
        assert_eq!(loaded(r#","update_ms":1040"#), Some(1040.0));
        assert_eq!(loaded(r#","update_ms":320"#), Some(320.0));
        assert_eq!(loaded(""), None);
        assert_eq!(loaded(r#","update_ms":"1040""#), None);
    }

    /// Measured on 2026-12-15 with a full NVIDIA card: the model lay on the
    /// CPU, and nothing in the log said why.
    #[test]
    fn a_loaded_line_names_the_devices_the_helper_passed_over_and_the_log_says_so() {
        let loaded = |more: &str| {
            let line = format!(
                r#"{{"event":"loaded","provider":"cpu","device":"cpu:0 Xeon","recognizer":"FrameSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1{more}}}"#
            );
            match parse_event(&line) {
                Some(HostEvent::Loaded { passed_over, .. }) => passed_over_note(&passed_over),
                other => panic!("{line}: {other:?}"),
            }
        };
        assert_eq!(
            loaded(
                r#","passed_over":["vulkan:0 RTX: OutOfMemoryException: 1129 MiB needed, 300 MiB free"]"#
            ),
            "; not on vulkan:0 RTX: OutOfMemoryException: 1129 MiB needed, 300 MiB free"
        );
        assert_eq!(
            loaded(r#","passed_over":["a","b"]"#),
            "; not on a; not on b"
        );
        assert_eq!(loaded(r#","passed_over":[]"#), "");
        assert_eq!(loaded(""), "");
    }

    #[test]
    fn the_ready_line_names_the_streams_update_interval_where_the_helper_said_it() {
        assert_eq!(
            update_note(Some(1040.0)),
            ", its streams update every 1040 ms"
        );
        assert_eq!(
            update_note(Some(320.0)),
            ", its streams update every 320 ms"
        );
        assert_eq!(update_note(None), "");
    }

    #[test]
    fn a_loaded_line_says_whether_the_helper_passes_word_lists_and_translating_on() {
        let loaded = |more: &str| {
            let line = format!(
                r#"{{"event":"loaded","provider":"metal","device":"Apple M1 Pro","recognizer":"EncoderDecoderSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":0,"footprint_mb":1{more}}}"#
            );
            match parse_event(&line) {
                Some(HostEvent::Loaded {
                    vocabulary,
                    translate,
                    ..
                }) => (vocabulary, translate),
                other => panic!("{line}: {other:?}"),
            }
        };
        // Whisper small: the helper passes both on.
        assert_eq!(
            loaded(r#","vocabulary":true,"translate":true"#),
            (true, true)
        );
        // Whisper large-v3-turbo doesn't translate.
        assert_eq!(
            loaded(r#","vocabulary":true,"translate":false"#),
            (true, false)
        );
        assert_eq!(loaded(""), (false, false));
        // Anything but `true` is no promise.
        assert_eq!(
            loaded(r#","vocabulary":"yes","translate":1"#),
            (false, false)
        );
    }

    #[test]
    fn an_update_is_confirmed_or_tentative_text_of_its_stream() {
        let partial = r#"{"event":"update","t_ms":2504.1,"stream":3,"kind":"partial","text":" prüfen wir","end_s":1.92,"received_s":2.24}"#;
        assert_eq!(
            parse_event(partial),
            Some(HostEvent::Update {
                stream: 3,
                update: StreamUpdate::Partial(" prüfen wir".to_string()),
            })
        );
        let confirmed = r#"{"event":"update","t_ms":2824.6,"stream":3,"kind":"final","text":"Heute","end_s":0.96,"received_s":2.56}"#;
        assert_eq!(
            parse_event(confirmed),
            Some(HostEvent::Update {
                stream: 3,
                update: StreamUpdate::Final("Heute".to_string()),
            })
        );
    }

    #[test]
    fn an_error_names_its_stream_or_its_request_when_it_has_one() {
        let of_a_stream =
            r#"{"event":"error","t_ms":1.0,"stream":2,"message":"ArgumentException: no language"}"#;
        assert_eq!(
            parse_event(of_a_stream),
            Some(HostEvent::Error {
                stream: Some(2),
                request: None,
                run: None,
                message: "ArgumentException: no language".to_string(),
            })
        );
        let of_a_load = r#"{"event":"error","t_ms":1.0,"request":"L","message":"InvalidOperationException: no provider loads the model"}"#;
        assert_eq!(
            parse_event(of_a_load),
            Some(HostEvent::Error {
                stream: None,
                request: Some("L".to_string()),
                run: None,
                message: "InvalidOperationException: no provider loads the model".to_string(),
            })
        );
    }

    #[test]
    fn other_events_are_read_and_passed_over() {
        for line in [
            r#"{"event":"begun","t_ms":1.0,"stream":1}"#,
            r#"{"event":"cancelled","t_ms":9.0,"stream":1,"updates":4,"ms":3000,"footprint_mb":1200}"#,
            r#"{"event":"something-new","t_ms":9.0}"#,
        ] {
            assert_eq!(parse_event(line), Some(HostEvent::Other), "{line}");
        }
    }

    #[test]
    fn an_end_tells_its_stream_and_how_long_the_helper_took() {
        assert_eq!(
            parse_event(
                r#"{"event":"end","t_ms":9.0,"stream":3,"updates":0,"ms":212.5,"footprint_mb":1200}"#
            ),
            Some(HostEvent::End {
                stream: 3,
                ms: 212.5
            })
        );
    }

    #[test]
    fn a_line_that_is_no_event_is_not_read() {
        for line in [
            "",
            "Unhandled exception. System.InvalidOperationException",
            r#"{"event":"update","stream":1,"kind":"partial","te"#,
            r#"{"t_ms":1.0}"#,
            r#"["event","hello"]"#,
            // An update without its text, its stream or a known kind.
            r#"{"event":"update","stream":1,"kind":"partial"}"#,
            r#"{"event":"update","kind":"partial","text":"Heute"}"#,
            r#"{"event":"update","stream":1,"kind":"guess","text":"Heute"}"#,
        ] {
            assert_eq!(parse_event(line), None, "{line:?}");
        }
    }

    // Whole recordings: the frames and the events they add.

    #[test]
    fn a_load_for_whole_recordings_names_its_device_and_leaves_out_the_live_path() {
        let model = "/models/Parakeet \"Ultra\".gguf";
        // The CPU when the user chose it, else the helper's own choice.
        for (cpu_only, provider) in [(false, "auto"), (true, "cpu")] {
            let request = LoadRequest {
                model: PathBuf::from(model),
                cpu_only,
                live: false,
            };
            assert_eq!(
                json(&run_load_payload(&request)),
                serde_json::json!({ "model": model, "provider": provider, "live": false })
            );
        }
    }

    #[test]
    fn a_load_for_a_model_whose_own_stream_writes_the_text_warms_its_live_path_up() {
        // Nemotron 3.5 streams at the interval the helper was started with.
        let model = "/models/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
        for (cpu_only, provider) in [(false, "auto"), (true, "cpu")] {
            let request = LoadRequest {
                model: PathBuf::from(model),
                cpu_only,
                live: true,
            };
            assert_eq!(
                json(&run_load_payload(&request)),
                serde_json::json!({ "model": model, "provider": provider, "live": true })
            );
        }
    }

    #[test]
    fn a_load_with_its_live_path_asks_for_the_models_own_update_interval() {
        // Parakeet Unified's own stream updates every 1040 ms
        // (`danywhere_core::recognition::OWN_STREAM_UPDATE_MS`).
        let model = "/models/parakeet-unified-en-0.6b-Q8_0.gguf";
        let with_live = LoadRequest {
            model: PathBuf::from(model),
            cpu_only: false,
            live: true,
        };
        assert_eq!(
            json(&run_load_payload(&with_live)),
            serde_json::json!({
                "model": model,
                "provider": "auto",
                "live": true,
                "update_ms": 1040,
            })
        );
        // Without its live path it streams nothing, and asks for nothing.
        let whole = LoadRequest {
            live: false,
            ..with_live
        };
        assert_eq!(
            json(&run_load_payload(&whole)),
            serde_json::json!({ "model": model, "provider": "auto", "live": false })
        );
        // The live preview's process keeps the interval it was started with.
        for payload in [
            load_payload(Path::new(model)),
            stream_load_payload(Path::new(model), true),
        ] {
            assert!(json(&payload).get("update_ms").is_none(), "{payload:?}");
        }
        // Another quantization is the same model, with the same seams.
        let other_numbers = LoadRequest {
            model: PathBuf::from("/models/parakeet-unified-en-0.6b-F32.gguf"),
            cpu_only: false,
            live: true,
        };
        assert_eq!(json(&run_load_payload(&other_numbers))["update_ms"], 1040);
        // A file the catalog doesn't know is no model with an interval.
        let unknown = LoadRequest {
            model: PathBuf::from("/models/mine.gguf"),
            cpu_only: false,
            live: true,
        };
        assert!(json(&run_load_payload(&unknown)).get("update_ms").is_none());
    }

    #[test]
    fn a_run_goes_out_as_its_requests_length_the_request_and_the_floats() {
        // Without a language the request is nine bytes; its length is
        // little-endian, like a frame's.
        let payload = run_payload(1, &RunRequest::default(), &[1.0, -0.5]);
        assert_eq!(payload[..4], [9, 0, 0, 0]);
        assert_eq!(payload[4..13], *b"{\"run\":1}");
        assert_eq!(payload[13..], audio_payload(&[1.0, -0.5])[..]);

        let german = RunRequest {
            language: Some("de".to_string()),
            ..Default::default()
        };
        let payload = run_payload(12, &german, &[0.25; 512]);
        let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        assert_eq!(
            json(&payload[4..4 + length]),
            serde_json::json!({ "run": 12, "language": "de" })
        );
        assert_eq!(payload[4 + length..], audio_payload(&[0.25; 512])[..]);

        // Its frame: the tag, then the whole payload's length.
        let frame = encode_frame(TAG_RUN, &payload);
        assert_eq!(frame[0], b'R');
        assert_eq!(frame[1..5], (payload.len() as i32).to_le_bytes());
        assert_eq!(frame.len(), 5 + payload.len());
    }

    /// The JSON object at the head of a run's payload.
    fn run_head(payload: &[u8]) -> serde_json::Value {
        let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        json(&payload[4..4 + length])
    }

    #[test]
    fn a_run_carries_its_word_lists_and_what_else_it_asks_for() {
        let terms = || vec!["Okonkwo".to_string(), "Brehmer, Aylin".to_string()];
        let everything = RunRequest {
            language: Some("de".to_string()),
            vocabulary: terms(),
            translate: true,
            retry_failed: true,
            only_there: false,
        };
        let payload = run_payload(3, &everything, &[0.25; 64]);
        assert_eq!(
            run_head(&payload),
            serde_json::json!({
                "run": 3,
                "language": "de",
                // A list, in its order: the helper makes the prompt of it
                // and drops the last terms of a list that is too long.
                "vocabulary": ["Okonkwo", "Brehmer, Aylin"],
                "translate": true,
                "retry": true,
            })
        );
        // The samples follow the request, wherever it ends.
        let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        assert_eq!(payload[4 + length..], audio_payload(&[0.25; 64])[..]);
    }

    #[test]
    fn a_run_names_only_what_it_asks_for() {
        // What a run doesn't ask for is left out, so that a helper from
        // before these wishes reads the request it always read.
        let words_only = RunRequest {
            vocabulary: vec!["Okonkwo".to_string()],
            ..Default::default()
        };
        assert_eq!(
            run_head(&run_payload(4, &words_only, &[0.0; 8])),
            serde_json::json!({ "run": 4, "vocabulary": ["Okonkwo"] })
        );
        let translating = RunRequest {
            translate: true,
            ..Default::default()
        };
        assert_eq!(
            run_head(&run_payload(5, &translating, &[0.0; 8])),
            serde_json::json!({ "run": 5, "translate": true })
        );
        let trying_again = RunRequest {
            language: Some("en".to_string()),
            retry_failed: true,
            ..Default::default()
        };
        assert_eq!(
            run_head(&run_payload(6, &trying_again, &[0.0; 8])),
            serde_json::json!({ "run": 6, "language": "en", "retry": true })
        );
    }

    #[test]
    fn a_transcript_is_a_runs_text_with_the_language_the_model_found_or_without_one() {
        let detected = r#"{"event":"transcript","t_ms":2504.1,"run":4,"text":" Heute prüfen wir.","language":"de","ms":123.5,"footprint_mb":1180.5}"#;
        assert_eq!(
            parse_event(detected),
            Some(HostEvent::Transcript {
                run: 4,
                // As the helper wrote it, its leading space included.
                text: " Heute prüfen wir.".to_string(),
                language: Some("de".to_string()),
            })
        );
        // A recording without speech: an empty text is a text. The model
        // reports no language, or the request named one.
        let silent = r#"{"event":"transcript","t_ms":9.0,"run":1,"text":"","ms":12}"#;
        assert_eq!(
            parse_event(silent),
            Some(HostEvent::Transcript {
                run: 1,
                text: String::new(),
                language: None,
            })
        );
    }

    #[test]
    fn an_error_of_a_run_names_the_run_when_the_helper_could_read_its_number() {
        let failed = |run| {
            Some(HostEvent::Error {
                stream: None,
                request: Some("R".to_string()),
                run,
                message: "it failed".to_string(),
            })
        };
        let of_a_run = r#"{"event":"error","request":"R","run":2,"message":"it failed"}"#;
        assert_eq!(parse_event(of_a_run), failed(Some(2)));
        let unread = r#"{"event":"error","request":"R","message":"it failed"}"#;
        assert_eq!(parse_event(unread), failed(None));
    }

    #[test]
    fn a_language_line_names_every_language_with_its_probability() {
        let line = r#"{"event":"language","t_ms":80.5,"run":2,"languages":[{"code":"de","p":0.75},{"code":"en","p":0.25}],"ms":12.5}"#;
        assert_eq!(
            parse_event(line),
            Some(HostEvent::Language {
                run: 2,
                languages: vec![("de".to_string(), 0.75), ("en".to_string(), 0.25)],
            })
        );
        // Without its number, its languages or a language's values it is
        // no event.
        for line in [
            r#"{"event":"language","languages":[{"code":"de","p":1}]}"#,
            r#"{"event":"language","run":1}"#,
            r#"{"event":"language","run":1,"languages":[{"code":"de"}]}"#,
            r#"{"event":"language","run":1,"languages":[{"p":1}]}"#,
        ] {
            assert_eq!(parse_event(line), None, "{line}");
        }
    }

    #[test]
    fn a_transcript_without_its_text_or_its_run_is_no_event() {
        for line in [
            r#"{"event":"transcript","run":1,"language":"de"}"#,
            r#"{"event":"transcript","text":"Heute"}"#,
            // A run or a text of another kind is none.
            r#"{"event":"transcript","run":"1","text":"Heute"}"#,
            r#"{"event":"transcript","run":1,"text":7}"#,
        ] {
            assert_eq!(parse_event(line), None, "{line}");
        }
    }

    // The engine without its helper: it loads nothing, and after two tries
    // it says so, so that no further dictation waits for it.

    #[test]
    fn without_its_program_the_engine_loads_nothing_and_gives_up_after_two_tries() {
        let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
        let model = Path::new("/no/such/model.gguf");
        assert!(!engine.load(model));
        assert!(!engine.failing(), "one failed start may be chance");
        assert!(engine
            .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
            .is_none());
        assert!(!engine.load(model));
        assert!(engine.failing());
    }

    #[test]
    fn letting_go_of_nothing_is_no_failure() {
        let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
        engine.unload();
        engine.unload();
        assert!(!engine.failing());
    }

    /// The engine with a helper that is a shell script: what the real
    /// processes do, without Sharplight or a model.
    #[cfg(unix)]
    pub(crate) mod with_a_process {
        use super::super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::time::Duration;

        pub(crate) const MODEL: &str = "/models/preview.gguf";

        /// Prints the engine's warnings, so that a test that fails shows
        /// them. Why a helper didn't start is told nowhere else: the engine
        /// logs the system's error (`Speech host: couldn't start …`) and
        /// answers only that nothing loaded.
        struct PrintedWarnings;

        impl log::Log for PrintedWarnings {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }

            fn log(&self, record: &log::Record) {
                println!("{}: {}", record.level(), record.args());
            }

            fn flush(&self) {}
        }

        /// Has the warnings printed from now on, in every test of this
        /// program: a program has one logger.
        fn print_the_warnings() {
            static PRINTED: PrintedWarnings = PrintedWarnings;
            if log::set_logger(&PRINTED).is_ok() {
                log::set_max_level(log::LevelFilter::Warn);
            }
        }

        /// A helper that runs `script` after its shebang.
        pub(crate) fn helper(folder: &Path, script: &str) -> PathBuf {
            let path = folder.join("danywhere-live-host");
            print_the_warnings();
            danywhere_core::test_program::write(&path, &format!("#!/bin/sh\n{script}\n"));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        /// Waits until `done`, five seconds at most; whether it came.
        pub(crate) fn wait_until(done: impl Fn() -> bool) -> bool {
            let limit = Instant::now() + Duration::from_secs(5);
            while !done() {
                if Instant::now() > limit {
                    return false;
                }
                thread::sleep(Duration::from_millis(5));
            }
            true
        }

        pub(crate) const HELLO: &str =
            r#"echo '{"event":"hello","protocol":1,"sharplight":"fake"}'"#;
        pub(crate) const LOADED: &str = r#"echo '{"event":"loaded","provider":"cpu","device":"fake","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1}'"#;

        /// The bytes of the load frame for [`MODEL`] and of a begin frame's
        /// head: a script that reads so many has seen a stream begin.
        pub(crate) fn until_a_stream_begins() -> usize {
            encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len() + 5
        }

        #[test]
        fn a_load_for_streams_follows_the_setting_at_each_load() {
            let folder = tempfile::tempdir().unwrap();
            let frames = folder.path().join("frames");
            let script = format!("{HELLO}\n{LOADED}\ncat > '{}'", frames.display());
            let cpu = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let engine =
                HostEngine::new(helper(folder.path(), &script), None).streams_on_cpu_when({
                    let cpu = Arc::clone(&cpu);
                    move || cpu.load(std::sync::atomic::Ordering::SeqCst)
                });
            assert!(engine.load(Path::new(MODEL)));
            let written = || {
                String::from_utf8_lossy(&std::fs::read(&frames).unwrap_or_default()).into_owned()
            };
            assert!(
                wait_until(|| written().contains(r#""provider":"cpu""#)),
                "the load frame: {:?}",
                written()
            );
            assert!(
                !written().contains(r#""provider":"auto""#),
                "{:?}",
                written()
            );
        }

        #[test]
        fn a_stream_gets_the_helpers_updates_and_none_after_it_ended() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
                 echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"partial\",\"text\":\"Heute\"}}'\n\
                 echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"final\",\"text\":\"Heute\"}}'\n\
                 echo '{{\"event\":\"update\",\"stream\":7,\"kind\":\"final\",\"text\":\" fremd\"}}'\n\
                 cat > /dev/null",
                until_a_stream_begins()
            );
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            assert!(engine.load(Path::new(MODEL)));
            let got = Arc::new(Mutex::new(Vec::new()));
            let sink = {
                let got = Arc::clone(&got);
                Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
            };
            let mut stream = engine
                .begin_stream(&StreamRequest::default(), sink)
                .expect("a stream begins in the running helper");
            stream.feed(&[0.25; 512]);
            assert!(
                wait_until(|| got.lock().unwrap().len() == 2),
                "got {:?}",
                got.lock().unwrap()
            );
            // The update of stream 7 belongs to no stream of this engine.
            assert_eq!(
                *got.lock().unwrap(),
                vec![
                    StreamUpdate::Partial("Heute".to_string()),
                    StreamUpdate::Final("Heute".to_string()),
                ]
            );
            drop(stream);
            assert!(!engine.failing());
        }

        // Warming the held model up again (`SpeechEngine::rewarm`): a second
        // of silence in a stream of its own, which ends instead of being
        // dropped, so that the helper decodes it; never beside a stream.

        /// A helper that says it runs and has loaded, then keeps every
        /// byte it is sent in the file `<helper>.frames`.
        pub(crate) fn keeps_frames(folder: &Path) -> PathBuf {
            helper(folder, &format!("{HELLO}\n{LOADED}\ncat > \"$0.frames\""))
        }

        /// The whole frames `helper` has kept so far, each with its tag
        /// and its payload.
        pub(crate) fn kept(helper: &Path) -> Vec<(u8, Vec<u8>)> {
            let bytes = std::fs::read(format!("{}.frames", helper.display())).unwrap_or_default();
            let mut frames = Vec::new();
            let mut at = 0;
            while at + 5 <= bytes.len() {
                let length = i32::from_le_bytes([
                    bytes[at + 1],
                    bytes[at + 2],
                    bytes[at + 3],
                    bytes[at + 4],
                ]) as usize;
                if at + 5 + length > bytes.len() {
                    break;
                }
                frames.push((bytes[at], bytes[at + 5..at + 5 + length].to_vec()));
                at += 5 + length;
            }
            frames
        }

        /// The tags of the frames `helper` has kept, in order.
        pub(crate) fn tags(helper: &Path) -> String {
            kept(helper).iter().map(|(tag, _)| *tag as char).collect()
        }

        /// The bytes of a rewarm's frames.
        fn rewarm_bytes() -> usize {
            encode_frame(TAG_BEGIN, &begin_payload(&StreamRequest::default())).len()
                + encode_frame(TAG_AUDIO, &audio_payload(&[0.0; REWARM_SAMPLES])).len()
                + encode_frame(TAG_END, &[]).len()
        }

        #[test]
        fn without_a_process_nothing_is_warmed_up_again_and_none_starts() {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(keeps_frames(folder.path()), None);
            assert_eq!(engine.rewarm(), Rewarm::NotLoaded);
            assert_eq!(lock(&engine.host).started, 0);
        }

        #[test]
        fn warming_up_again_sends_a_second_of_silence_as_a_stream_that_ends() {
            let folder = tempfile::tempdir().unwrap();
            let helper = keeps_frames(folder.path());
            let engine = HostEngine::new(helper.clone(), None);
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            assert!(
                wait_until(|| tags(&helper) == "LBAE"),
                "kept {:?}",
                tags(&helper)
            );
            let frames = kept(&helper);
            assert_eq!(frames[1].1, b"{}", "no language: nothing is shown");
            assert_eq!(frames[2].1.len(), 16_000 * 4, "one second at 16 kHz");
            assert!(frames[2].1.iter().all(|byte| *byte == 0), "of silence");
            assert!(frames[3].1.is_empty());
        }

        #[test]
        fn warming_up_again_never_cuts_into_a_running_stream() {
            let folder = tempfile::tempdir().unwrap();
            let helper = keeps_frames(folder.path());
            let engine = HostEngine::new(helper.clone(), None);
            assert!(engine.load(Path::new(MODEL)));
            let request = StreamRequest {
                language: Some("de".to_string()),
            };
            let mut stream = engine
                .begin_stream(&request, Box::new(|_| {}))
                .expect("a stream begins in the running helper");
            stream.feed(&[0.25; 512]);
            assert_eq!(engine.rewarm(), Rewarm::Streaming);
            drop(stream);
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            // The stream as it was, then the rewarm after its reset.
            assert!(
                wait_until(|| tags(&helper) == "LBAXBAE"),
                "kept {:?}",
                tags(&helper)
            );
        }

        #[test]
        fn a_stream_begun_after_a_rewarm_gets_its_updates_and_not_the_rewarms() {
            let folder = tempfile::tempdir().unwrap();
            // The helper counts the rewarm's stream as its first.
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
                 echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"partial\",\"text\":\"still\"}}'\n\
                 echo '{{\"event\":\"update\",\"stream\":2,\"kind\":\"partial\",\"text\":\"Heute\"}}'\n\
                 cat > /dev/null",
                until_a_stream_begins() + rewarm_bytes()
            );
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            let got = Arc::new(Mutex::new(Vec::new()));
            let sink = {
                let got = Arc::clone(&got);
                Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
            };
            let _stream = engine
                .begin_stream(&StreamRequest::default(), sink)
                .expect("a stream begins in the running helper");
            assert!(
                wait_until(|| !got.lock().unwrap().is_empty()),
                "the stream's update came"
            );
            assert_eq!(
                *got.lock().unwrap(),
                vec![StreamUpdate::Partial("Heute".to_string())]
            );
        }

        #[test]
        fn asked_again_while_the_helper_still_warms_up_nothing_more_is_sent() {
            let folder = tempfile::tempdir().unwrap();
            let helper = keeps_frames(folder.path());
            let engine = HostEngine::new(helper.clone(), None);
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            assert!(
                wait_until(|| tags(&helper) == "LBAE"),
                "kept {:?}",
                tags(&helper)
            );
            thread::sleep(Duration::from_millis(100));
            assert_eq!(tags(&helper), "LBAE");
        }

        #[test]
        fn once_the_helper_says_a_rewarm_has_ended_the_next_one_is_sent() {
            let folder = tempfile::tempdir().unwrap();
            // It reads the load and the first rewarm, says that stream has
            // ended and keeps what comes after.
            let script = format!(
                "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
                 echo '{{\"event\":\"end\",\"stream\":1,\"updates\":0,\"ms\":12.5,\"footprint_mb\":1}}'\n\
                 cat > \"$0.frames\"",
                encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len() + rewarm_bytes()
            );
            let helper = helper(folder.path(), &script);
            let engine = HostEngine::new(helper.clone(), None);
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            assert!(
                wait_until(|| lock(&engine.rewarming).is_none()),
                "the helper said the stream has ended"
            );
            assert_eq!(engine.rewarm(), Rewarm::Asked);
            assert!(
                wait_until(|| tags(&helper) == "BAE"),
                "kept {:?}",
                tags(&helper)
            );
        }

        #[test]
        fn a_helper_that_ends_before_it_loaded_counts_as_a_failed_start() {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(helper(folder.path(), &format!("{HELLO}\nexit 1")), None);
            let model = Path::new(MODEL);
            assert!(engine.load(model), "the process starts");
            assert!(
                wait_until(|| lock(&engine.health).own_device.failures() == 1),
                "its end before loading is one failure"
            );
            assert!(!engine.failing());
            // The next dictation starts it again; it ends again. Right after
            // its output closed, the system may not have the process's end
            // yet; `load` replaces it all the same.
            assert!(engine.load(model));
            let started = lock(&engine.host).started;
            assert!(
                wait_until(|| engine.failing()),
                "processes started: {started}, failures: {}, the process counts as running now: {:?}",
                lock(&engine.health).own_device.failures(),
                lock(&engine.host)
                    .running
                    .as_mut()
                    .map(|running| matches!(running.child.try_wait(), Ok(None)))
            );
        }

        #[test]
        fn a_helper_whose_output_closed_is_replaced_before_its_process_has_ended() {
            let folder = tempfile::tempdir().unwrap();
            // It closes its output and stays: what a helper that ends looks
            // like in the moment between the end of its output and the
            // system having the end of its process.
            let engine = HostEngine::new(
                helper(folder.path(), &format!("{HELLO}\nexec >&-\nread rest")),
                None,
            );
            let model = Path::new(MODEL);
            assert!(engine.load(model), "the process starts");
            assert!(
                wait_until(|| lock(&engine.health).own_device.failures() == 1),
                "the end of its output before loading is one failure"
            );
            // Nothing is read from it any more, so the next dictation gets a
            // new process, whether the old one has ended yet or not.
            assert!(engine.load(model));
            assert_eq!(
                lock(&engine.host).started,
                2,
                "the next load starts the helper again"
            );
        }

        #[test]
        fn a_helper_that_cannot_load_its_model_counts_once_and_is_replaced() {
            let folder = tempfile::tempdir().unwrap();
            let script = format!(
                "{HELLO}\n\
                 echo '{{\"event\":\"error\",\"request\":\"L\",\"message\":\"no provider loads the model\"}}'\n\
                 cat > /dev/null"
            );
            let engine = HostEngine::new(helper(folder.path(), &script), None);
            let model = Path::new(MODEL);
            assert!(engine.load(model));
            assert!(wait_until(
                || lock(&engine.health).own_device.failures() == 1
            ));
            assert_eq!(lock(&engine.host).started, 1);
            // The broken process is replaced, and its end isn't counted a
            // second time.
            assert!(engine.load(model));
            assert_eq!(lock(&engine.host).started, 2);
            assert!(wait_until(|| engine.failing()));
            assert_eq!(lock(&engine.health).own_device.failures(), 2);
        }

        #[test]
        fn a_helper_that_loads_clears_the_failures_before_it() {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(
                helper(
                    folder.path(),
                    &format!("{HELLO}\n{LOADED}\ncat > /dev/null"),
                ),
                None,
            );
            lock(&engine.health).own_device.failed(Instant::now());
            assert!(engine.load(Path::new(MODEL)));
            assert!(wait_until(
                || lock(&engine.health).own_device.failures() == 0
            ));
            // Asked again for the same model, it keeps its process.
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(lock(&engine.host).started, 1);
        }

        #[test]
        fn letting_the_model_go_ends_the_process_and_is_no_failure() {
            let folder = tempfile::tempdir().unwrap();
            // It never loads: ended by the engine itself, that is no failed
            // start.
            let engine = HostEngine::new(
                helper(folder.path(), &format!("{HELLO}\ncat > /dev/null")),
                None,
            );
            assert!(engine.load(Path::new(MODEL)));
            engine.unload();
            assert!(lock(&engine.host).running.is_none());
            assert!(engine
                .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
                .is_none());
            thread::sleep(Duration::from_millis(100));
            assert_eq!(lock(&engine.health).own_device.failures(), 0);
            // The next load starts a new process.
            assert!(engine.load(Path::new(MODEL)));
            assert_eq!(lock(&engine.host).started, 2);
        }

        #[test]
        fn a_helper_that_speaks_another_protocol_is_not_used() {
            let folder = tempfile::tempdir().unwrap();
            let script = r#"echo '{"event":"hello","protocol":2,"sharplight":"later"}'
cat > /dev/null"#;
            let engine = HostEngine::new(helper(folder.path(), script), None);
            assert!(engine.load(Path::new(MODEL)));
            assert!(wait_until(
                || lock(&engine.health).own_device.failures() == 1
            ));
            assert!(engine.load(Path::new(MODEL)));
            assert!(wait_until(|| engine.failing()));
        }

        #[test]
        fn another_model_gets_a_process_of_its_own() {
            let folder = tempfile::tempdir().unwrap();
            let engine = HostEngine::new(
                helper(
                    folder.path(),
                    &format!("{HELLO}\n{LOADED}\ncat > /dev/null"),
                ),
                None,
            );
            assert!(engine.load(Path::new(MODEL)));
            assert!(engine.load(Path::new("/models/another.gguf")));
            assert_eq!(lock(&engine.host).started, 2);
            thread::sleep(Duration::from_millis(100));
            assert!(!engine.failing(), "the first one was ended on purpose");
        }
    }
}

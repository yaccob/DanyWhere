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
use danywhere_core::recognition::{LastPiece, LoadRequest, Loaded, RunRequest, RunText};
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
        /// The last of the pieces the text came in; a helper from before
        /// this field, and a text of one piece, say nothing of it.
        last: Option<LastPiece>,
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
            last: value.get("last").and_then(|last| {
                Some(LastPiece {
                    text: last.get("text")?.as_str()?.to_string(),
                    start_ms: last.get("start_ms")?.as_u64()?,
                })
            }),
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
                last,
            }) => {
                answers.note(|heard| {
                    heard.run = Some(RunAnswer {
                        run: Some(run),
                        result: Ok(RunText {
                            text,
                            language,
                            last,
                        }),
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

impl Running {
    /// Whether the helper process has ended for the engine: the system has
    /// its end, or its output closed. A helper that ends closes its output a
    /// moment before the system has the end of its process; nothing is read
    /// from it after that, so it has ended from then on, whatever the system
    /// says of its process yet.
    fn has_ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None)) || lock(&self.answers.heard).ended
    }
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
            let ended = running.has_ended();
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
mod tests;

//! DanyWhere: the live preview's helper process (a trial, 2026-12-06:
//! `danywhere_core::live_preview`). `danywhere-live-host` holds a streaming
//! speech model with Sharplight; this module speaks its protocol, which the
//! head of `src-live-host/Program.cs` describes:
//!
//! - to its standard input, binary frames: one byte tag, the payload's
//!   length as a little-endian `i32`, the payload. `B` begins a stream (the
//!   language as UTF-8), `A` carries audio (little-endian `f32` samples,
//!   16 kHz mono), `X` drops the stream;
//! - from its standard output, one JSON object per line: `ready`, `begun`,
//!   `update` (confirmed or tentative text of a stream), `end`,
//!   `cancelled`, `error`.
//!
//! [`HelperPreview`] runs the process and is the port's engine
//! (`live_preview::PreviewEngine`). The helper starts with the first
//! dictation it previews and keeps its model until the app ends or the
//! helper does; one that ended is started again by the next dictation. It
//! ends by itself when its standard input closes, so it never outlives the
//! app.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use danywhere_core::live_preview::{
    PreviewEngine, PreviewSink, PreviewStream, PreviewText, PreviewUpdate,
};
use log::{debug, info, warn};

/// The rate of the audio the helper is sent: what the recorder hands out.
const SAMPLE_RATE: f64 = 16_000.0;

/// Begins a stream; the payload is its language.
pub const TAG_BEGIN: u8 = b'B';
/// Audio of the running stream.
pub const TAG_AUDIO: u8 = b'A';
/// Drops the running stream without confirming the rest. A preview never
/// needs the rest: the inserted text is the dictation's model's.
pub const TAG_CANCEL: u8 = b'X';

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

/// One line of the helper's standard output, as far as the app reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// The model is loaded and warm.
    Ready {
        sharplight: String,
        load_ms: f64,
        prepare_ms: f64,
        footprint_mb: f64,
    },
    /// Text of the stream numbered `stream` (the helper counts its streams
    /// from 1).
    Update { stream: u64, update: PreviewUpdate },
    /// The helper or one of its streams failed.
    Error {
        stream: Option<u64>,
        message: String,
    },
    /// An event the app has no use for (`begun`, `end`, `cancelled`, or
    /// one a later helper adds).
    Other,
}

/// Reads one line of the helper's standard output; `None` for a line that
/// is no event (no JSON object with an `event`, or an update without its
/// values).
pub fn parse_event(line: &str) -> Option<HostEvent> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let number = |key: &str| value.get(key).and_then(|v| v.as_f64()).unwrap_or_default();
    let stream = value.get("stream").and_then(|v| v.as_u64());
    Some(match value.get("event")?.as_str()? {
        "ready" => HostEvent::Ready {
            sharplight: text("sharplight").unwrap_or_default(),
            load_ms: number("load_ms"),
            prepare_ms: number("prepare_ms"),
            footprint_mb: number("footprint_mb"),
        },
        "update" => {
            let shown = text("text")?;
            let update = match value.get("kind")?.as_str()? {
                "final" => PreviewUpdate::Final(shown),
                "partial" => PreviewUpdate::Partial(shown),
                _ => return None,
            };
            HostEvent::Update {
                stream: stream?,
                update,
            }
        }
        "error" => HostEvent::Error {
            stream,
            message: text("message").unwrap_or_default(),
        },
        _ => HostEvent::Other,
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A moment of a stream: the audio fed until then and the time since the
/// stream began.
#[derive(Clone, Copy)]
struct Mark {
    audio_s: f64,
    wall_s: f64,
}

/// What a stream's log line tells of it: how much it was fed and how soon
/// its first words showed.
#[derive(Default)]
struct Marks {
    begun: Option<Instant>,
    fed_samples: u64,
    updates: u32,
    first_text: Option<Mark>,
    first_confirmed: Option<Mark>,
}

impl Marks {
    fn fed_s(&self) -> f64 {
        self.fed_samples as f64 / SAMPLE_RATE
    }

    /// Notes `update`: the first text of any kind and the first confirmed
    /// one, each with the audio fed until now.
    fn note(&mut self, update: &PreviewUpdate) {
        self.updates += 1;
        let (text, confirmed) = match update {
            PreviewUpdate::Final(text) => (text, true),
            PreviewUpdate::Partial(text) => (text, false),
        };
        if text.trim().is_empty() {
            return;
        }
        let now = Mark {
            audio_s: self.fed_s(),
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

/// What the helper shows now: the stream its updates belong to, its text so
/// far and where the text goes.
#[derive(Default)]
struct Current {
    /// The helper process the stream runs in (counted from 1 as they
    /// start) and the stream's number in it. A process counts its streams
    /// from 1, so only both together name a stream.
    process: u64,
    stream: u64,
    text: PreviewText,
    /// `None` once the stream has ended: nothing more is shown.
    sink: Option<PreviewSink>,
    marks: Marks,
}

/// Takes `update` of `stream` in helper process `process` into the text and
/// shows it, unless that stream is no longer the one shown.
fn show(current: &Mutex<Current>, process: u64, stream: u64, update: PreviewUpdate) {
    let mut current = lock(current);
    if (current.process, current.stream) != (process, stream) || current.sink.is_none() {
        return;
    }
    current.marks.note(&update);
    current.text.apply(update);
    // Under the lock: a stream that ends waits for a text on its way, and
    // nothing is shown after it.
    if let Some(sink) = &current.sink {
        sink(
            current.text.committed.as_str(),
            current.text.tentative.as_str(),
        );
    }
}

/// Writes the queued frames to the helper's standard input, until the
/// queue's senders are gone or the helper's input is.
fn write_frames(mut input: ChildStdin, queued: mpsc::Receiver<Vec<u8>>) {
    for frame in queued {
        if let Err(error) = input.write_all(&frame).and_then(|()| input.flush()) {
            debug!("live preview host: its input closed ({error})");
            return;
        }
    }
}

/// Reads helper process `process`'s standard output until it closes: shows
/// its updates, logs the rest.
fn read_events(output: impl BufRead, process: u64, current: &Mutex<Current>) {
    for line in output.lines().map_while(Result::ok) {
        match parse_event(&line) {
            Some(HostEvent::Ready {
                sharplight,
                load_ms,
                prepare_ms,
                footprint_mb,
            }) => info!(
                "Live preview: helper process {process} is ready (Sharplight {sharplight}, \
                 model loaded in {load_ms:.0} ms, warmed up in {prepare_ms:.0} ms, \
                 footprint {footprint_mb:.0} MB)"
            ),
            Some(HostEvent::Update { stream, update }) => show(current, process, stream, update),
            Some(HostEvent::Error { stream, message }) => match stream {
                Some(stream) => warn!("live preview host: stream {stream} failed: {message}"),
                None => warn!("live preview host: {message}"),
            },
            Some(HostEvent::Other) => {}
            None => debug!("live preview host: a line that is no event: {line}"),
        }
    }
    debug!("live preview host: process {process} closed its output");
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
    /// The streams begun in it.
    streams: u64,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Nothing to say goodbye to: the helper only reads its model, and
        // its streams are previews.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Helper {
    /// The helper processes started so far.
    started: u64,
    running: Option<Running>,
}

/// The preview engine in the helper process `danywhere-live-host`.
pub struct HelperPreview {
    executable: PathBuf,
    /// Where the preview's model is now; `None` while it isn't installed.
    model: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    helper: Mutex<Helper>,
    current: Arc<Mutex<Current>>,
}

impl HelperPreview {
    /// The engine that runs `executable` with the model `model` finds when
    /// the first dictation is previewed. Nothing starts before that.
    pub fn new(executable: PathBuf, model: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>) -> Self {
        Self {
            executable,
            model,
            helper: Mutex::default(),
            current: Arc::default(),
        }
    }

    /// Starts helper process `process`, with the threads that write its
    /// frames and read its answers and its complaints. Doesn't wait for the
    /// model: the frames wait in the pipe until the helper has loaded it.
    fn start(&self, process: u64) -> Option<Running> {
        let Some(model) = (self.model)() else {
            warn!(
                "Live preview: its model isn't installed, so no words show beside the \
                 dictation's model"
            );
            return None;
        };
        let mut child = match Command::new(&self.executable)
            .arg("--model")
            .arg(&model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                warn!(
                    "Live preview: couldn't start {}: {error}",
                    self.executable.display()
                );
                return None;
            }
        };
        let (Some(input), Some(output), Some(complaints)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            warn!("Live preview: the helper process came without its pipes");
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        let (frames, queued) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || write_frames(input, queued));
        let current = Arc::clone(&self.current);
        thread::spawn(move || read_events(BufReader::new(output), process, &current));
        thread::spawn(move || {
            for line in BufReader::new(complaints).lines().map_while(Result::ok) {
                warn!("live preview host: {line}");
            }
        });
        info!(
            "Live preview: started helper process {process} ({}) with {}",
            self.executable.display(),
            model.display()
        );
        Some(Running {
            child,
            frames,
            process,
            streams: 0,
        })
    }
}

impl PreviewEngine for HelperPreview {
    fn begin(&self, language: &str, text: PreviewSink) -> Option<Box<dyn PreviewStream>> {
        let mut helper = lock(&self.helper);
        // A helper that ended (a crash, a kill) is started again.
        let ended = helper
            .running
            .as_mut()
            .is_some_and(|running| !matches!(running.child.try_wait(), Ok(None)));
        if ended {
            warn!("Live preview: the helper process ended; starting it again");
            helper.running = None;
        }
        if helper.running.is_none() {
            helper.started += 1;
            let process = helper.started;
            helper.running = Some(self.start(process)?);
        }
        let running = helper.running.as_mut()?;
        running.streams += 1;
        let (process, stream) = (running.process, running.streams);
        let frames = running.frames.clone();
        *lock(&self.current) = Current {
            process,
            stream,
            text: PreviewText::default(),
            sink: Some(text),
            marks: Marks {
                begun: Some(Instant::now()),
                ..Marks::default()
            },
        };
        if frames
            .send(encode_frame(TAG_BEGIN, language.as_bytes()))
            .is_err()
        {
            // The writer is gone: the helper's input closed under it.
            warn!("Live preview: the helper process takes no frames");
            lock(&self.current).sink = None;
            helper.running = None;
            return None;
        }
        Some(Box::new(HelperStream {
            process,
            stream,
            frames,
            current: Arc::clone(&self.current),
        }))
    }
}

/// One recording's preview in the helper.
struct HelperStream {
    process: u64,
    stream: u64,
    frames: mpsc::Sender<Vec<u8>>,
    current: Arc<Mutex<Current>>,
}

impl HelperStream {
    /// Whether `current` still shows this stream.
    fn is_shown(&self, current: &Current) -> bool {
        (current.process, current.stream) == (self.process, self.stream)
    }
}

impl PreviewStream for HelperStream {
    fn feed(&mut self, pcm: &[f32]) {
        // Queued for the writer: a helper that is slow or stuck never holds
        // up the recording's worker.
        let _ = self
            .frames
            .send(encode_frame(TAG_AUDIO, &audio_payload(pcm)));
        let mut current = lock(&self.current);
        if self.is_shown(&current) {
            current.marks.fed_samples += pcm.len() as u64;
        }
    }
}

impl Drop for HelperStream {
    fn drop(&mut self) {
        let _ = self.frames.send(encode_frame(TAG_CANCEL, &[]));
        let mut current = lock(&self.current);
        if !self.is_shown(&current) {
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
            "Live preview: stream {} of helper process {} ended after {:.2} s of audio and \
             {} updates; first text: {}; first confirmed text: {}",
            self.stream,
            self.process,
            marks.fed_s(),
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
            encode_frame(TAG_BEGIN, b"de"),
            vec![b'B', 2, 0, 0, 0, b'd', b'e']
        );
        assert_eq!(encode_frame(TAG_CANCEL, &[]), vec![b'X', 0, 0, 0, 0]);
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

    #[test]
    fn a_ready_line_tells_what_the_helper_loaded() {
        let line = r#"{"event":"ready","t_ms":1834.2,"sharplight":"0.6.0-local.g87dc95981+87dc9598","model":"/m/nemotron.gguf","device":"Apple M1 Pro","recognizer":"FrameSpeechRecognizer","load_ms":812.5,"prepare_ms":1021,"update_ms":320,"footprint_mb":1180.5}"#;
        // The numbers are whole or halves, which a float holds exactly.
        assert_eq!(
            parse_event(line),
            Some(HostEvent::Ready {
                sharplight: "0.6.0-local.g87dc95981+87dc9598".to_string(),
                load_ms: 812.5,
                prepare_ms: 1021.0,
                footprint_mb: 1180.5,
            })
        );
    }

    #[test]
    fn an_update_is_confirmed_or_tentative_text_of_its_stream() {
        let partial = r#"{"event":"update","t_ms":2504.1,"stream":3,"kind":"partial","text":" prüfen wir","end_s":1.92,"received_s":2.24}"#;
        assert_eq!(
            parse_event(partial),
            Some(HostEvent::Update {
                stream: 3,
                update: PreviewUpdate::Partial(" prüfen wir".to_string()),
            })
        );
        let confirmed = r#"{"event":"update","t_ms":2824.6,"stream":3,"kind":"final","text":"Heute","end_s":0.96,"received_s":2.56}"#;
        assert_eq!(
            parse_event(confirmed),
            Some(HostEvent::Update {
                stream: 3,
                update: PreviewUpdate::Final("Heute".to_string()),
            })
        );
    }

    #[test]
    fn an_error_names_its_stream_when_it_has_one() {
        let of_a_stream =
            r#"{"event":"error","t_ms":1.0,"stream":2,"message":"ArgumentException: no language"}"#;
        assert_eq!(
            parse_event(of_a_stream),
            Some(HostEvent::Error {
                stream: Some(2),
                message: "ArgumentException: no language".to_string(),
            })
        );
        let of_the_helper =
            r#"{"event":"error","t_ms":1.0,"message":"provider metal is not available"}"#;
        assert_eq!(
            parse_event(of_the_helper),
            Some(HostEvent::Error {
                stream: None,
                message: "provider metal is not available".to_string(),
            })
        );
    }

    #[test]
    fn other_events_are_read_and_passed_over() {
        for line in [
            r#"{"event":"begun","t_ms":1.0,"stream":1}"#,
            r#"{"event":"end","t_ms":9.0,"stream":1,"updates":12,"ms":8000.5,"footprint_mb":1200}"#,
            r#"{"event":"cancelled","t_ms":9.0,"stream":1,"updates":4,"ms":3000,"footprint_mb":1200}"#,
            r#"{"event":"something-new","t_ms":9.0}"#,
        ] {
            assert_eq!(parse_event(line), Some(HostEvent::Other), "{line}");
        }
    }

    #[test]
    fn a_line_that_is_no_event_is_not_read() {
        for line in [
            "",
            "Unhandled exception. System.InvalidOperationException",
            r#"{"event":"update","stream":1,"kind":"partial","te"#,
            r#"{"t_ms":1.0}"#,
            r#"["event","ready"]"#,
            // An update without its text, its stream or a known kind.
            r#"{"event":"update","stream":1,"kind":"partial"}"#,
            r#"{"event":"update","kind":"partial","text":"Heute"}"#,
            r#"{"event":"update","stream":1,"kind":"guess","text":"Heute"}"#,
        ] {
            assert_eq!(parse_event(line), None, "{line:?}");
        }
    }

    // The engine without its helper: a dictation then shows no words and is
    // transcribed as always.

    fn no_text() -> PreviewSink {
        Box::new(|_: &str, _: &str| {})
    }

    #[test]
    fn without_its_program_the_engine_begins_no_preview() {
        let model = PathBuf::from("/no/such/model.gguf");
        let engine = HelperPreview::new(
            PathBuf::from("/no/such/danywhere-live-host"),
            Arc::new(move || Some(model.clone())),
        );
        assert!(engine.begin("de", no_text()).is_none());
        // The next dictation tries again: nothing is kept of the failure.
        assert!(engine.begin("de", no_text()).is_none());
    }

    #[test]
    fn without_its_model_the_engine_starts_no_program() {
        // The test's own executable would run if the engine started it.
        let engine = HelperPreview::new(
            std::env::current_exe().expect("the test's executable"),
            Arc::new(|| None::<PathBuf>),
        );
        assert!(engine.begin("en", no_text()).is_none());
    }
}

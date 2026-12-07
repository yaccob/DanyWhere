//! The protocol of the helper `danywhere-live-host`, from the helper's side:
//! what the app sends is read here, and what the helper answers is written
//! here. The head of `src-live-host/Program.cs` describes it, and
//! `src-tauri/crates/danywhere-transcription/src/speech_host.rs` is the app's
//! side of it.
//!
//! - Standard input, binary frames, little-endian: one byte tag, the
//!   payload's length as an `i32`, the payload ([`read_frame`]). `L` loads a
//!   model ([`parse_load`]), `B` begins a stream ([`parse_begin`]), `A`
//!   carries audio ([`samples`]), `E` ends the stream, `X` drops it, `R` runs
//!   a whole recording ([`parse_run`]).
//! - Standard output, one JSON object per line ([`Emitter`]): its `event`,
//!   the milliseconds since the process started, then the event's own values.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use serde_json::Value;

/// The version of the requests and events; the app refuses a helper that
/// speaks another.
pub const PROTOCOL: u64 = 1;

/// The rate of the audio frames and of a whole recording: what DanyWhere's
/// recorder hands out.
pub const SAMPLE_RATE: u32 = 16_000;

/// The longest payload taken: ten minutes of audio. A frame of a stream never
/// comes near it, so more is a broken stream and ends the process; a whole
/// recording has to stay below it too, its header included.
pub const MAX_PAYLOAD: usize = SAMPLE_RATE as usize * 4 * 600;

/// Loads a model.
pub const TAG_LOAD: u8 = b'L';
/// Begins a stream.
pub const TAG_BEGIN: u8 = b'B';
/// Audio of the running stream.
pub const TAG_AUDIO: u8 = b'A';
/// Ends the running stream once all its audio is decoded.
pub const TAG_END: u8 = b'E';
/// Drops the running stream without confirming the rest.
pub const TAG_RESET: u8 = b'X';
/// Runs a whole recording.
pub const TAG_RUN: u8 = b'R';

/// One frame of the standard input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub tag: u8,
    pub payload: Vec<u8>,
}

/// Reads the next frame. `Ok(None)` when the input ends, also inside a frame:
/// the app is gone, and so is whatever it was about to say. `Err` for a frame
/// that can't be one (a length below zero or above [`MAX_PAYLOAD`]): nothing
/// after it can be read either.
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<Frame>> {
    let mut header = [0u8; 5];
    if !read_whole(input, &mut header)? {
        return Ok(None);
    }
    let tag = header[0];
    let length = i32::from_le_bytes([header[1], header[2], header[3], header[4]]);
    if length < 0 || length as usize > MAX_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame '{}' with length {length}", tag as char),
        ));
    }
    let mut payload = vec![0u8; length as usize];
    if !read_whole(input, &mut payload)? {
        return Ok(None);
    }
    Ok(Some(Frame { tag, payload }))
}

/// Fills `buffer`; `false` when the input ends before it is full.
fn read_whole(input: &mut impl Read, buffer: &mut [u8]) -> io::Result<bool> {
    let mut read = 0;
    while read < buffer.len() {
        match input.read(&mut buffer[read..]) {
            Ok(0) => return Ok(false),
            Ok(n) => read += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// What an `L` frame asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Load {
    /// The model's file.
    pub model: PathBuf,
    /// `auto`, or a provider's name (`metal`, `vulkan`, `cpu`).
    pub provider: String,
    /// Whether the live path is warmed up too; `false` for a model that only
    /// runs whole recordings.
    pub live: bool,
}

/// Reads an `L` frame's payload: a JSON object with the model's path, and
/// maybe its provider (`auto` without one) and `"live": false`.
pub fn parse_load(payload: &[u8]) -> Result<Load, String> {
    let request = object(payload)?;
    let model = request
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .ok_or("load without a model")?;
    let provider = request
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("auto");
    let live = match request.get("live") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(live)) => *live,
        Some(other) => return Err(format!("load with \"live\": {other}")),
    };
    Ok(Load {
        model: PathBuf::from(model),
        provider: provider.to_string(),
        live,
    })
}

/// Reads a `B` frame's payload: the stream's language, when it names one.
/// An empty payload, an object without a language and an empty language all
/// leave it to the model.
pub fn parse_begin(payload: &[u8]) -> Result<Option<String>, String> {
    if payload.is_empty() {
        return Ok(None);
    }
    Ok(language(&object(payload)?))
}

/// What an `R` frame asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The caller's number of the run, which the answer gives back.
    pub run: u64,
    pub language: Option<String>,
    pub samples: Vec<f32>,
}

/// Why an `R` frame is no run, with the run's number once it could be read:
/// the answer names it then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunError {
    pub run: Option<u64>,
    pub message: String,
}

/// Reads an `R` frame's payload: the length of a JSON object as an `i32`,
/// the object (`{"run": n}`, maybe with a language), then the recording's
/// samples.
pub fn parse_run(payload: &[u8]) -> Result<Run, RunError> {
    let unnumbered = |message: String| RunError { run: None, message };
    if payload.len() < 4 {
        return Err(unnumbered("run without a header".to_string()));
    }
    let head = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    if head < 0 || head as usize > payload.len() - 4 {
        return Err(unnumbered(format!(
            "run with a header of {head} bytes in a payload of {}",
            payload.len()
        )));
    }
    let head = head as usize;
    let request = object(&payload[4..4 + head]).map_err(unnumbered)?;
    let run = request
        .get("run")
        .and_then(Value::as_u64)
        .ok_or_else(|| unnumbered("run without its number".to_string()))?;
    let rest = &payload[4 + head..];
    if !rest.len().is_multiple_of(4) {
        return Err(RunError {
            run: Some(run),
            message: format!(
                "run with {} bytes of samples, which are no whole 32-bit floats",
                rest.len()
            ),
        });
    }
    Ok(Run {
        run,
        language: language(&request),
        samples: samples(rest),
    })
}

/// The samples of an `A` frame's payload, or of a run's: little-endian
/// `f32`. Bytes after the last whole sample are left out.
pub fn samples(payload: &[u8]) -> Vec<f32> {
    payload
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

fn object(payload: &[u8]) -> Result<Value, String> {
    let value: Value =
        serde_json::from_slice(payload).map_err(|error| format!("no JSON: {error}"))?;
    if value.is_object() {
        Ok(value)
    } else {
        Err("no JSON object".to_string())
    }
}

fn language(request: &Value) -> Option<String> {
    request
        .get("language")
        .and_then(Value::as_str)
        .filter(|language| !language.is_empty())
        .map(str::to_string)
}

/// One line of the standard output.
#[derive(Debug, Clone)]
pub struct Event {
    name: &'static str,
    values: Vec<(&'static str, Value)>,
}

impl Event {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            values: Vec::new(),
        }
    }

    /// Adds a value; the line keeps the order they are added in.
    pub fn with(mut self, key: &'static str, value: impl Into<Value>) -> Self {
        self.values.push((key, value.into()));
        self
    }

    /// Adds a value when there is one.
    pub fn with_some(self, key: &'static str, value: Option<impl Into<Value>>) -> Self {
        match value {
            Some(value) => self.with(key, value),
            None => self,
        }
    }
}

/// `value` with one decimal, as the helper's times and sizes are told.
pub fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// `value` with three decimals, as a stream's seconds are told.
pub fn thousandths(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

struct Output {
    out: Mutex<Box<dyn Write + Send>>,
    started: Instant,
}

/// Writes the events, one line each. Shared between the thread that serves
/// the requests and the engine's thread that tells a stream's updates: a line
/// is written whole or not at all.
#[derive(Clone)]
pub struct Emitter {
    output: Arc<Output>,
}

impl Emitter {
    /// An emitter to `out`, whose clock starts now.
    pub fn new(out: impl Write + Send + 'static) -> Self {
        Self {
            output: Arc::new(Output {
                out: Mutex::new(Box::new(out)),
                started: Instant::now(),
            }),
        }
    }

    /// The milliseconds since the emitter was made.
    pub fn ms(&self) -> f64 {
        self.output.started.elapsed().as_secs_f64() * 1000.0
    }

    /// Writes `event` as one line and flushes it. An output that is gone is
    /// passed over: the app that would read it is gone too, and the end of
    /// the input ends the process.
    pub fn emit(&self, event: Event) {
        let mut line = String::with_capacity(96);
        line.push_str("{\"event\":");
        line.push_str(&Value::from(event.name).to_string());
        line.push_str(",\"t_ms\":");
        line.push_str(&Value::from(tenths(self.ms())).to_string());
        for (key, value) in &event.values {
            line.push(',');
            line.push_str(&Value::from(*key).to_string());
            line.push(':');
            line.push_str(&value.to_string());
        }
        line.push_str("}\n");
        let mut out = self
            .output
            .out
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _ = out.write_all(line.as_bytes());
        let _ = out.flush();
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the tests of this crate share: the frames as the app builds
    //! them, and an output they can read back.

    use super::*;

    /// One frame as `speech_host::encode_frame` builds it.
    pub fn frame(tag: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = Vec::with_capacity(5 + payload.len());
        frame.push(tag);
        frame.extend_from_slice(&(payload.len() as i32).to_le_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    /// An audio payload as `speech_host::audio_payload` builds it.
    pub fn audio(pcm: &[f32]) -> Vec<u8> {
        pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect()
    }

    /// A run's payload as `speech_host::run_payload` builds it.
    pub fn run(head: &Value, pcm: &[f32]) -> Vec<u8> {
        let head = head.to_string().into_bytes();
        let mut payload = Vec::new();
        payload.extend_from_slice(&(head.len() as i32).to_le_bytes());
        payload.extend_from_slice(&head);
        payload.extend(audio(pcm));
        payload
    }

    /// An output the test keeps a hand on.
    #[derive(Clone, Default)]
    pub struct Written(Arc<Mutex<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Written {
        /// What was written, as text.
        pub fn text(&self) -> String {
            String::from_utf8(
                self.0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone(),
            )
            .expect("the output is UTF-8")
        }

        /// The lines written, each as the JSON object it is, without its
        /// time.
        pub fn events(&self) -> Vec<Value> {
            self.text()
                .lines()
                .map(|line| {
                    let mut event: Value = serde_json::from_str(line)
                        .unwrap_or_else(|error| panic!("no JSON line ({error}): {line}"));
                    let time = event
                        .as_object_mut()
                        .expect("an event is an object")
                        .remove("t_ms");
                    assert!(
                        time.is_some_and(|time| time.is_number()),
                        "an event tells its time: {line}"
                    );
                    event
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{audio, frame, run, Written};
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn frames_are_read_one_after_the_other_until_the_input_ends() {
        let mut bytes = frame(TAG_BEGIN, br#"{"language":"de"}"#);
        bytes.extend(frame(TAG_AUDIO, &audio(&[0.25, -0.5])));
        bytes.extend(frame(TAG_END, b""));
        let mut input = Cursor::new(bytes);

        assert_eq!(
            read_frame(&mut input).expect("a frame"),
            Some(Frame {
                tag: b'B',
                payload: br#"{"language":"de"}"#.to_vec()
            })
        );
        assert_eq!(
            read_frame(&mut input).expect("a frame"),
            Some(Frame {
                tag: b'A',
                payload: audio(&[0.25, -0.5])
            })
        );
        assert_eq!(
            read_frame(&mut input).expect("a frame"),
            Some(Frame {
                tag: b'E',
                payload: Vec::new()
            })
        );
        assert_eq!(read_frame(&mut input).expect("the end"), None);
    }

    #[test]
    fn an_input_that_ends_inside_a_frame_has_ended() {
        let whole = frame(TAG_AUDIO, &audio(&[1.0, 2.0, 3.0]));
        // Inside the header, right after it, and inside the payload.
        for cut in [1, 4, 5, 9, whole.len() - 1] {
            let mut input = Cursor::new(whole[..cut].to_vec());
            assert_eq!(
                read_frame(&mut input).expect("no error"),
                None,
                "cut after {cut} bytes"
            );
        }
    }

    #[test]
    fn a_length_below_zero_or_above_ten_minutes_of_audio_is_no_frame() {
        let mut negative = vec![TAG_AUDIO];
        negative.extend_from_slice(&(-1i32).to_le_bytes());
        let error = read_frame(&mut Cursor::new(negative)).expect_err("no frame");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("'A'"), "{error}");
        assert!(error.to_string().contains("-1"), "{error}");

        let mut huge = vec![TAG_RUN];
        huge.extend_from_slice(&((MAX_PAYLOAD + 1) as i32).to_le_bytes());
        let error = read_frame(&mut Cursor::new(huge)).expect_err("no frame");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        // Ten minutes exactly are taken: the header says so, the payload
        // isn't there, so the input has ended.
        let mut largest = vec![TAG_RUN];
        largest.extend_from_slice(&(MAX_PAYLOAD as i32).to_le_bytes());
        assert_eq!(
            read_frame(&mut Cursor::new(largest)).expect("no error"),
            None
        );
        assert_eq!(MAX_PAYLOAD, 38_400_000);
    }

    #[test]
    fn a_load_names_its_model_and_may_name_a_provider_and_leave_out_the_live_path() {
        // As `speech_host::load_payload` and `run_load_payload` build them.
        let stream = json!({ "model": "/models/nemotron.gguf", "provider": "auto" }).to_string();
        assert_eq!(
            parse_load(stream.as_bytes()),
            Ok(Load {
                model: PathBuf::from("/models/nemotron.gguf"),
                provider: "auto".to_string(),
                live: true
            })
        );
        let whole = json!({ "model": "/models/parakeet.gguf", "provider": "cpu", "live": false })
            .to_string();
        assert_eq!(
            parse_load(whole.as_bytes()),
            Ok(Load {
                model: PathBuf::from("/models/parakeet.gguf"),
                provider: "cpu".to_string(),
                live: false
            })
        );
    }

    #[test]
    fn a_load_without_a_provider_or_with_nulls_takes_the_defaults() {
        let bare = parse_load(br#"{"model":"m.gguf"}"#).expect("a load");
        assert_eq!((bare.provider.as_str(), bare.live), ("auto", true));
        let nulls =
            parse_load(br#"{"model":"m.gguf","provider":null,"live":null}"#).expect("a load");
        assert_eq!((nulls.provider.as_str(), nulls.live), ("auto", true));
    }

    #[test]
    fn a_load_without_a_model_or_without_json_is_refused() {
        for payload in [
            &br#"{"provider":"auto"}"#[..],
            br#"{"model":null}"#,
            br#"{"model":""}"#,
            br#"["m.gguf"]"#,
            b"m.gguf",
            b"",
        ] {
            assert!(
                parse_load(payload).is_err(),
                "{}",
                String::from_utf8_lossy(payload)
            );
        }
        assert!(parse_load(br#"{"model":"m.gguf","live":"no"}"#).is_err());
    }

    #[test]
    fn a_stream_begins_with_its_language_or_leaves_it_to_the_model() {
        // As `speech_host::begin_payload` builds them.
        assert_eq!(
            parse_begin(json!({ "language": "de" }).to_string().as_bytes()),
            Ok(Some("de".to_string()))
        );
        assert_eq!(parse_begin(json!({}).to_string().as_bytes()), Ok(None));
        assert_eq!(parse_begin(b""), Ok(None));
        assert_eq!(parse_begin(br#"{"language":""}"#), Ok(None));
        assert_eq!(parse_begin(br#"{"language":null}"#), Ok(None));
        assert!(parse_begin(b"de").is_err());
    }

    #[test]
    fn a_run_carries_its_number_its_language_and_its_samples() {
        let pcm = [0.0f32, 1.0, -1.0, f32::MIN_POSITIVE, 0.123_456_79];
        // As `speech_host::run_payload` builds them.
        let named = parse_run(&run(&json!({ "run": 7, "language": "en" }), &pcm)).expect("a run");
        assert_eq!(named.run, 7);
        assert_eq!(named.language.as_deref(), Some("en"));
        assert_eq!(
            named
                .samples
                .iter()
                .map(|s| s.to_bits())
                .collect::<Vec<_>>(),
            pcm.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
        );

        let bare = parse_run(&run(&json!({ "run": 8 }), &pcm)).expect("a run");
        assert_eq!((bare.run, bare.language), (8, None));

        let silent = parse_run(&run(&json!({ "run": 9 }), &[])).expect("a run");
        assert_eq!((silent.run, silent.samples.len()), (9, 0));
    }

    #[test]
    fn a_run_that_cant_be_read_says_so_with_its_number_once_that_is_known() {
        // Too short for a header's length.
        assert_eq!(parse_run(&[1, 0]).expect_err("no run").run, None);

        // A header longer than the payload, and one below zero.
        let mut beyond = 100i32.to_le_bytes().to_vec();
        beyond.extend_from_slice(br#"{"run":1}"#);
        let error = parse_run(&beyond).expect_err("no run");
        assert_eq!(error.run, None);
        assert!(error.message.contains("100"), "{}", error.message);
        let mut negative = (-1i32).to_le_bytes().to_vec();
        negative.extend_from_slice(br#"{"run":1}"#);
        assert_eq!(parse_run(&negative).expect_err("no run").run, None);

        // An object without a number, and no object.
        assert_eq!(
            parse_run(&run(&json!({ "language": "de" }), &[0.5]))
                .expect_err("no run")
                .run,
            None
        );
        assert_eq!(
            parse_run(&run(&json!([3]), &[0.5]))
                .expect_err("no run")
                .run,
            None
        );

        // Samples that are no whole floats: the number is known by then.
        let mut ragged = run(&json!({ "run": 4 }), &[0.5]);
        ragged.push(0);
        let error = parse_run(&ragged).expect_err("no run");
        assert_eq!(error.run, Some(4));
        assert!(error.message.contains('5'), "{}", error.message);
    }

    #[test]
    fn audio_is_whole_floats_and_what_follows_the_last_one_is_left_out() {
        let pcm = [0.5f32, -0.25, 1.0];
        let mut payload = audio(&pcm);
        assert_eq!(samples(&payload), pcm);
        payload.extend_from_slice(&[1, 2, 3]);
        assert_eq!(samples(&payload), pcm);
        assert_eq!(samples(&[1, 2, 3]), Vec::<f32>::new());
    }

    #[test]
    fn an_event_is_one_line_with_its_name_its_time_and_its_values_in_order() {
        let written = Written::default();
        let emitter = Emitter::new(written.clone());
        emitter.emit(
            Event::new("update")
                .with("stream", 3)
                .with("kind", "partial")
                .with("text", "Größe „zwölf“\n")
                .with_some("language", None::<String>)
                .with_some("run", Some(5)),
        );
        let text = written.text();
        assert!(
            text.starts_with("{\"event\":\"update\",\"t_ms\":"),
            "{text}"
        );
        assert!(text.ends_with("}\n"), "{text}");
        assert_eq!(text.matches('\n').count(), 1, "{text}");
        // Words outside ASCII stay as they are; a line break inside a text
        // doesn't break the line.
        assert!(text.contains("Größe „zwölf“\\n"), "{text}");
        let stream = text.find("\"stream\"").expect("stream");
        let kind = text.find("\"kind\"").expect("kind");
        let words = text.find("\"text\"").expect("text");
        let run = text.find("\"run\"").expect("run");
        assert!(stream < kind && kind < words && words < run, "{text}");
        assert_eq!(
            written.events(),
            vec![json!({
                "event": "update", "stream": 3, "kind": "partial",
                "text": "Größe „zwölf“\n", "run": 5
            })]
        );
    }

    #[test]
    fn lines_of_several_threads_never_run_into_each_other() {
        let written = Written::default();
        let emitter = Emitter::new(written.clone());
        let threads: Vec<_> = (0..4)
            .map(|thread| {
                let emitter = emitter.clone();
                std::thread::spawn(move || {
                    for line in 0..100 {
                        emitter.emit(
                            Event::new("update")
                                .with("stream", thread)
                                .with("text", "x".repeat(200))
                                .with("line", line),
                        );
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("a thread");
        }
        // `events` fails on a line that is no JSON object.
        assert_eq!(written.events().len(), 400);
    }

    #[test]
    fn times_and_seconds_are_rounded_as_the_helper_tells_them() {
        assert_eq!(tenths(12.345), 12.3);
        assert_eq!(tenths(0.05), 0.1);
        assert_eq!(thousandths(1.23456), 1.235);
    }
}

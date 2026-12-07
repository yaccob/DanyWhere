//! What the worker does with the app's requests, as the helper
//! `danywhere-live-host` does it (`src-live-host/Program.cs`): it holds one
//! model, runs one stream or one whole recording at a time, and answers
//! every request with events. A request that fails is answered with an
//! error and the next one is read; only a frame that can't be read at all
//! ends the serving.
//!
//! The engine is behind a port (`crate::engine`), so everything here runs
//! in tests without Sharplight and without a model.

use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;

use crate::device_choice::candidates;
use crate::engine::{Device, Engine, Model, Stream, Update};
use crate::protocol::{
    parse_begin, parse_load, parse_run, read_frame, samples, tenths, thousandths, Emitter, Event,
    Load, PROTOCOL, SAMPLE_RATE, TAG_AUDIO, TAG_BEGIN, TAG_END, TAG_LOAD, TAG_RESET, TAG_RUN,
};

/// The silence a warm-up runs: one second, as the helper warms a model up.
const WARM_UP_SAMPLES: usize = SAMPLE_RATE as usize;

/// The worker: an engine, where its events go, and what it is told of the
/// computer it runs on.
pub struct Worker<'a> {
    pub engine: &'a dyn Engine,
    pub out: Emitter,
    /// The process's memory in MB as the system counts it; -1 where it
    /// can't be read.
    pub footprint: &'a dyn Fn() -> f64,
    /// This system's GPU provider, which `auto` tries before the CPU.
    pub gpu_provider: &'a str,
    /// How much new audio makes the engine look for a stream's next update,
    /// in milliseconds.
    pub update_ms: u32,
    /// The system as `hello` tells it, such as `osx-arm64`.
    pub os: &'a str,
}

/// A loaded model, and what the `loaded` event tells of it.
pub struct Loaded {
    model: Box<dyn Model>,
    path: PathBuf,
    provider: String,
    device: String,
    load_ms: f64,
    prepare_ms: f64,
    live_ms: f64,
}

/// The stream in progress.
struct Running {
    id: u64,
    stream: Box<dyn Stream>,
    /// The updates told so far, counted where they are told.
    updates: Arc<AtomicU64>,
    begun_ms: f64,
    /// It said it failed: nothing more is fed to it.
    failed: bool,
}

impl Worker<'_> {
    /// Says that the process runs, before any request.
    pub fn hello(&self) {
        self.out.emit(
            Event::new("hello")
                .with("protocol", PROTOCOL)
                .with("sharplight", self.engine.version())
                .with("os", self.os)
                .with("update_ms", self.update_ms)
                .with("worker", "rust"),
        );
    }

    /// `--info`: the engine's build and each provider's devices, without a
    /// model. What a package check starts to see that the worker runs on
    /// the system it was built for.
    pub fn info(&self) {
        let mut providers = serde_json::Map::new();
        for name in [self.gpu_provider, "cpu"] {
            match self.engine.devices(name) {
                Ok(devices) => {
                    let devices: Vec<String> = devices.iter().map(Device::describe).collect();
                    providers.insert(name.to_string(), Value::from(devices));
                }
                Err(problem) => {
                    providers.insert(format!("{name}_error"), Value::from(problem));
                }
            }
        }
        self.out.emit(
            Event::new("info")
                .with("protocol", PROTOCOL)
                .with("sharplight", self.engine.version())
                .with("os", self.os)
                .with("worker", "rust")
                .with("providers", Value::Object(providers)),
        );
    }

    /// `--prepare`: loads the model, warms it up and says `prepared`. What
    /// the first start with a new Sharplight or a new system takes long
    /// for, done ahead of any dictation.
    pub fn prepare(&self, request: &Load) -> Result<(), String> {
        let loaded = self.load(request)?;
        self.out
            .emit(self.describe(Event::new("prepared"), &loaded));
        Ok(())
    }

    /// Loads the model `request` names and warms it up. `auto` tries this
    /// system's GPU provider and then the CPU: the engine never falls back
    /// by itself. Which of a provider's devices is tried is
    /// [`candidates`]'s; a provider gets one try, on the first of them.
    pub fn load(&self, request: &Load) -> Result<Loaded, String> {
        let names: Vec<&str> = if request.provider == "auto" {
            vec![self.gpu_provider, "cpu"]
        } else {
            vec![request.provider.as_str()]
        };
        let mut problems = Vec::new();
        for name in names {
            let devices = match self.engine.devices(name) {
                Ok(devices) => devices,
                Err(problem) => {
                    problems.push(format!("{name}: {problem}"));
                    continue;
                }
            };
            let Some(device) = candidates(&request.provider, name, devices)
                .into_iter()
                .next()
            else {
                problems.push(format!("{name}: no device"));
                continue;
            };
            match self.load_on(request, name, &device) {
                Ok(loaded) => return Ok(loaded),
                Err(problem) => problems.push(format!("{name}: {problem}")),
            }
        }
        Err(format!(
            "no provider loads the model ({})",
            problems.join("; ")
        ))
    }

    /// Loads the model on `device` and runs one second of silence through
    /// the path for whole recordings and, with `request.live`, through the
    /// live path, so that no dictation compiles anything.
    fn load_on(&self, request: &Load, provider: &str, device: &Device) -> Result<Loaded, String> {
        let started = self.out.ms();
        let model = self.engine.load(&request.model, device)?;
        let loaded = self.out.ms();
        let silence = vec![0.0f32; WARM_UP_SAMPLES];
        let language = model.warm_up_language();
        model.transcribe(&silence, language.as_deref())?;
        let prepared = self.out.ms();
        if request.live {
            let mut stream = model.begin(language.as_deref(), self.update_ms, Box::new(|_| {}))?;
            stream.push(&silence)?;
            stream.finish()?;
        }
        let live_ms = if request.live {
            self.out.ms() - prepared
        } else {
            0.0
        };
        Ok(Loaded {
            model,
            path: request.model.clone(),
            provider: provider.to_string(),
            device: device.describe(),
            load_ms: loaded - started,
            prepare_ms: prepared - loaded,
            live_ms,
        })
    }

    /// `event` with what is told of a loaded model.
    fn describe(&self, event: Event, loaded: &Loaded) -> Event {
        event
            .with("sharplight", self.engine.version())
            .with("model", loaded.path.to_string_lossy().into_owned())
            .with("provider", loaded.provider.clone())
            .with("device", loaded.device.clone())
            .with("recognizer", loaded.model.recognizer())
            .with("load_ms", tenths(loaded.load_ms))
            .with("prepare_ms", tenths(loaded.prepare_ms))
            .with("live_ms", tenths(loaded.live_ms))
            .with("footprint_mb", (self.footprint)())
    }

    /// Reads frames from `input` until it ends and answers each; a stream
    /// still running then is dropped. `Err` for a frame that can't be read
    /// at all: nothing after it can be read either.
    pub fn serve(&self, input: &mut impl Read) -> io::Result<()> {
        let mut loaded: Option<Loaded> = None;
        let mut running: Option<Running> = None;
        let mut streams = 0u64;
        let result = loop {
            let frame = match read_frame(input) {
                Ok(Some(frame)) => frame,
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            };
            match frame.tag {
                TAG_LOAD => {
                    self.stop(running.take(), true);
                    // The model held before is let go first: two don't fit
                    // everywhere.
                    loaded = None;
                    match parse_load(&frame.payload).and_then(|request| self.load(&request)) {
                        Ok(now) => {
                            self.out.emit(self.describe(Event::new("loaded"), &now));
                            loaded = Some(now);
                        }
                        Err(problem) => self.failed(frame.tag, None, problem),
                    }
                }
                TAG_BEGIN => {
                    self.stop(running.take(), true);
                    let Some(loaded) = &loaded else {
                        self.failed(frame.tag, None, "no model is loaded".to_string());
                        continue;
                    };
                    match parse_begin(&frame.payload) {
                        Ok(language) => {
                            streams += 1;
                            running = self.begin(streams, loaded, language.as_deref());
                        }
                        Err(problem) => self.failed(frame.tag, None, problem),
                    }
                }
                TAG_AUDIO => {
                    if let Some(running) = running.as_mut() {
                        if !running.failed && frame.payload.len() >= 4 {
                            if let Err(problem) = running.stream.push(&samples(&frame.payload)) {
                                running.failed = true;
                                self.stream_failed(running.id, problem);
                            }
                        }
                    }
                }
                TAG_END => self.stop(running.take(), false),
                TAG_RESET => self.stop(running.take(), true),
                TAG_RUN => self.run(loaded.as_ref(), running.is_some(), &frame.payload),
                // A later app may send what this worker doesn't know: said,
                // and passed over.
                unknown => self.failed(
                    unknown,
                    None,
                    format!("unknown request '{}'", unknown as char),
                ),
            }
        };
        self.stop(running.take(), true);
        result
    }

    /// Begins stream `id` on the loaded model and says `begun`. A stream
    /// the engine doesn't begin is counted all the same, as the app counts
    /// it: it is said begun, failed and ended, and `None` runs.
    fn begin(&self, id: u64, loaded: &Loaded, language: Option<&str>) -> Option<Running> {
        let updates = Arc::new(AtomicU64::new(0));
        let sink = {
            let out = self.out.clone();
            let updates = Arc::clone(&updates);
            Box::new(move |update: Update| {
                updates.fetch_add(1, Ordering::Relaxed);
                out.emit(
                    Event::new("update")
                        .with("stream", id)
                        .with("kind", if update.confirmed { "final" } else { "partial" })
                        .with("text", update.text)
                        .with("end_s", thousandths(update.end_s))
                        .with("received_s", thousandths(update.received_s)),
                );
            })
        };
        let begun_ms = self.out.ms();
        let begun = loaded.model.begin(language, self.update_ms, sink);
        self.out.emit(Event::new("begun").with("stream", id));
        match begun {
            Ok(stream) => Some(Running {
                id,
                stream,
                updates,
                begun_ms,
                failed: false,
            }),
            Err(problem) => {
                self.stream_failed(id, problem);
                self.ended("end", id, 0, begun_ms);
                None
            }
        }
    }

    /// Ends `running`: with `cancel` it is dropped and says `cancelled`,
    /// else its rest is decoded and told and it says `end`.
    fn stop(&self, running: Option<Running>, cancel: bool) {
        let Some(running) = running else {
            return;
        };
        let Running {
            id,
            stream,
            updates,
            begun_ms,
            failed,
        } = running;
        if cancel {
            stream.cancel();
        } else if let Err(problem) = stream.finish() {
            if !failed {
                self.stream_failed(id, problem);
            }
        }
        let name = if cancel { "cancelled" } else { "end" };
        self.ended(name, id, updates.load(Ordering::Relaxed), begun_ms);
    }

    fn ended(&self, name: &'static str, id: u64, updates: u64, begun_ms: f64) {
        self.out.emit(
            Event::new(name)
                .with("stream", id)
                .with("updates", updates)
                .with("ms", tenths(self.out.ms() - begun_ms))
                .with("footprint_mb", (self.footprint)()),
        );
    }

    /// Transcribes one whole recording and says its `transcript`, or an
    /// error that names the run as soon as its number is read. Refused
    /// without a model and while a stream runs, which goes on. Nothing else
    /// is read meanwhile: what cancels a run is the end of the process.
    fn run(&self, loaded: Option<&Loaded>, streaming: bool, payload: &[u8]) {
        let run = match parse_run(payload) {
            Ok(run) => run,
            Err(refused) => return self.failed(TAG_RUN, refused.run, refused.message),
        };
        let number = Some(run.run);
        let Some(loaded) = loaded else {
            return self.failed(TAG_RUN, number, "no model is loaded".to_string());
        };
        if streaming {
            return self.failed(TAG_RUN, number, "a stream is running".to_string());
        }
        let mut text = String::new();
        let mut heard = None;
        let mut ms = 0.0;
        // A recording without samples is answered with an empty text.
        if !run.samples.is_empty() {
            let started = self.out.ms();
            match loaded
                .model
                .transcribe(&run.samples, run.language.as_deref())
            {
                Ok(transcript) => {
                    ms = self.out.ms() - started;
                    text = transcript.text;
                    heard = transcript.language;
                }
                Err(problem) => return self.failed(TAG_RUN, number, problem),
            }
        }
        // A language the request named is not told back: only one the
        // result names by itself is news to the caller.
        let detected = heard.filter(|heard| run.language.is_none() && !heard.is_empty());
        self.out.emit(
            Event::new("transcript")
                .with("run", run.run)
                .with("text", text)
                .with_some("language", detected)
                .with("ms", tenths(ms))
                .with("footprint_mb", (self.footprint)()),
        );
    }

    /// Says that the request `tag` failed, with the number of the run it
    /// was about where one is known; the worker goes on.
    fn failed(&self, tag: u8, run: Option<u64>, message: String) {
        self.out.emit(
            Event::new("error")
                .with("request", (tag as char).to_string())
                .with_some("run", run)
                .with("message", message),
        );
    }

    /// Says that stream `id` failed.
    fn stream_failed(&self, id: u64, message: String) {
        self.out.emit(
            Event::new("error")
                .with("stream", id)
                .with("message", message),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{DeviceKind, Transcript, UpdateSink};
    use crate::protocol::testing::{audio, frame, run as run_payload, Written};
    use serde_json::json;
    use std::cell::RefCell;
    use std::io::Cursor;
    use std::path::Path;
    use std::rc::Rc;

    /// What the fake engine was asked, in order, and how often.
    #[derive(Default)]
    struct Asked {
        log: Vec<String>,
        transcribes: usize,
        begins: usize,
        pushes: usize,
    }

    /// How the fake model behaves.
    #[derive(Clone)]
    struct Behaviour {
        text: String,
        heard: Option<String>,
        warm_up_language: Option<String>,
        /// The transcription that fails, counted from 1 (the first is the
        /// load's warm-up), and every one after it.
        transcribe_fails_from: Option<usize>,
        /// The same for the streams' beginnings (the first is the warm-up
        /// of a load with the live path).
        begin_fails_from: Option<usize>,
        /// The same for audio pushed to any stream (the first is the
        /// warm-up's).
        push_fails_from: Option<usize>,
        finish_fails: bool,
    }

    impl Default for Behaviour {
        fn default() -> Self {
            Self {
                text: " Guten Morgen.".to_string(),
                heard: None,
                warm_up_language: None,
                transcribe_fails_from: None,
                begin_fails_from: None,
                push_fails_from: None,
                finish_fails: false,
            }
        }
    }

    struct FakeEngine {
        asked: Rc<RefCell<Asked>>,
        providers: Vec<(&'static str, Result<Vec<Device>, String>)>,
        /// The devices a load fails on.
        broken: Vec<&'static str>,
        behaviour: Behaviour,
    }

    fn graphics_card() -> Device {
        Device {
            id: "metal:0".to_string(),
            name: "Apple M1 Pro".to_string(),
            kind: DeviceKind::IntegratedGpu,
        }
    }

    fn processor() -> Device {
        Device {
            id: "cpu:0".to_string(),
            name: "CPU".to_string(),
            kind: DeviceKind::Cpu,
        }
    }

    impl Default for FakeEngine {
        fn default() -> Self {
            Self {
                asked: Rc::default(),
                providers: vec![
                    ("metal", Ok(vec![graphics_card()])),
                    ("cpu", Ok(vec![processor()])),
                ],
                broken: Vec::new(),
                behaviour: Behaviour::default(),
            }
        }
    }

    impl Engine for FakeEngine {
        fn version(&self) -> String {
            "0.6.0-fake+0123456789".to_string()
        }

        fn devices(&self, provider: &str) -> Result<Vec<Device>, String> {
            self.asked
                .borrow_mut()
                .log
                .push(format!("devices {provider}"));
            self.providers
                .iter()
                .find(|(name, _)| *name == provider)
                .map(|(_, devices)| devices.clone())
                .unwrap_or_else(|| Err("not available".to_string()))
        }

        fn load(&self, model: &Path, device: &Device) -> Result<Box<dyn Model>, String> {
            self.asked
                .borrow_mut()
                .log
                .push(format!("load {} on {}", model.display(), device.id));
            if self.broken.contains(&device.id.as_str()) {
                return Err("the device failed".to_string());
            }
            Ok(Box::new(FakeModel {
                asked: Rc::clone(&self.asked),
                behaviour: self.behaviour.clone(),
            }))
        }
    }

    struct FakeModel {
        asked: Rc<RefCell<Asked>>,
        behaviour: Behaviour,
    }

    impl Drop for FakeModel {
        fn drop(&mut self) {
            self.asked
                .borrow_mut()
                .log
                .push("model dropped".to_string());
        }
    }

    impl Model for FakeModel {
        fn recognizer(&self) -> String {
            "fake-recognizer".to_string()
        }

        fn warm_up_language(&self) -> Option<String> {
            self.behaviour.warm_up_language.clone()
        }

        fn transcribe(
            &self,
            samples: &[f32],
            language: Option<&str>,
        ) -> Result<Transcript, String> {
            let mut asked = self.asked.borrow_mut();
            asked.transcribes += 1;
            asked.log.push(format!(
                "transcribe {} language={language:?}",
                samples.len()
            ));
            if self
                .behaviour
                .transcribe_fails_from
                .is_some_and(|from| asked.transcribes >= from)
            {
                return Err("the model failed".to_string());
            }
            Ok(Transcript {
                text: self.behaviour.text.clone(),
                language: self.behaviour.heard.clone(),
            })
        }

        fn begin(
            &self,
            language: Option<&str>,
            update_ms: u32,
            sink: UpdateSink,
        ) -> Result<Box<dyn Stream>, String> {
            let mut asked = self.asked.borrow_mut();
            asked.begins += 1;
            asked
                .log
                .push(format!("begin language={language:?} update_ms={update_ms}"));
            if self
                .behaviour
                .begin_fails_from
                .is_some_and(|from| asked.begins >= from)
            {
                return Err("the stream didn't begin".to_string());
            }
            Ok(Box::new(FakeStream {
                asked: Rc::clone(&self.asked),
                behaviour: self.behaviour.clone(),
                sink,
                pushed: 0,
            }))
        }
    }

    /// A stream that tells one tentative text for every push and one
    /// confirmed text at its end.
    struct FakeStream {
        asked: Rc<RefCell<Asked>>,
        behaviour: Behaviour,
        sink: UpdateSink,
        pushed: usize,
    }

    impl FakeStream {
        fn tell(&mut self, confirmed: bool, text: String) {
            let seconds = self.pushed as f64 / f64::from(SAMPLE_RATE);
            (self.sink)(Update {
                confirmed,
                text,
                end_s: seconds,
                received_s: seconds,
            });
        }
    }

    impl Stream for FakeStream {
        fn push(&mut self, samples: &[f32]) -> Result<(), String> {
            {
                let mut asked = self.asked.borrow_mut();
                asked.pushes += 1;
                asked.log.push(format!("push {}", samples.len()));
                if self
                    .behaviour
                    .push_fails_from
                    .is_some_and(|from| asked.pushes >= from)
                {
                    return Err("the stream broke".to_string());
                }
            }
            self.pushed += samples.len();
            self.tell(false, format!(" heard {}", self.pushed));
            Ok(())
        }

        fn finish(mut self: Box<Self>) -> Result<(), String> {
            self.asked.borrow_mut().log.push("finish".to_string());
            if self.behaviour.finish_fails {
                return Err("the rest wasn't decoded".to_string());
            }
            let pushed = self.pushed;
            self.tell(true, format!(" all {pushed}"));
            Ok(())
        }

        fn cancel(self: Box<Self>) {
            self.asked.borrow_mut().log.push("cancel".to_string());
        }
    }

    /// What a serving left: its events without their times, what the engine
    /// was asked, and how it ended.
    struct Served {
        events: Vec<Value>,
        log: Vec<String>,
        result: io::Result<()>,
    }

    impl Served {
        /// The names of the events, in order.
        fn names(&self) -> Vec<&str> {
            self.events
                .iter()
                .map(|event| event["event"].as_str().expect("an event's name"))
                .collect()
        }

        /// What the engine was asked after the first load and its warm-up.
        fn asked_after(&self, entry: &str) -> Vec<&str> {
            let at = self
                .log
                .iter()
                .position(|line| line == entry)
                .unwrap_or_else(|| panic!("{entry} is not in {:?}", self.log));
            self.log[at + 1..].iter().map(String::as_str).collect()
        }
    }

    fn worker<'a>(
        engine: &'a FakeEngine,
        written: &Written,
        footprint: &'a dyn Fn() -> f64,
    ) -> Worker<'a> {
        Worker {
            engine,
            out: Emitter::new(written.clone()),
            footprint,
            gpu_provider: "metal",
            update_ms: 100,
            os: "osx-arm64",
        }
    }

    fn serve(engine: &FakeEngine, frames: &[Vec<u8>]) -> Served {
        let written = Written::default();
        let footprint = || 123.4;
        let result = worker(engine, &written, &footprint).serve(&mut Cursor::new(frames.concat()));
        let log = engine.asked.borrow().log.clone();
        Served {
            events: written.events(),
            log,
            result,
        }
    }

    const MODEL: &str = "/models/nemotron.gguf";

    /// A load for streams, as `speech_host::load_payload` builds it.
    fn load() -> Vec<u8> {
        frame(
            TAG_LOAD,
            json!({ "model": MODEL, "provider": "auto" })
                .to_string()
                .as_bytes(),
        )
    }

    /// A load for whole recordings, as `speech_host::run_load_payload`
    /// builds it.
    fn load_whole(provider: &str) -> Vec<u8> {
        frame(
            TAG_LOAD,
            json!({ "model": MODEL, "provider": provider, "live": false })
                .to_string()
                .as_bytes(),
        )
    }

    fn begin(language: Option<&str>) -> Vec<u8> {
        let payload = match language {
            Some(language) => json!({ "language": language }),
            None => json!({}),
        };
        frame(TAG_BEGIN, payload.to_string().as_bytes())
    }

    fn feed(samples: usize) -> Vec<u8> {
        frame(TAG_AUDIO, &audio(&vec![0.1; samples]))
    }

    fn end() -> Vec<u8> {
        frame(TAG_END, b"")
    }

    fn reset() -> Vec<u8> {
        frame(TAG_RESET, b"")
    }

    fn recording(run: u64, language: Option<&str>, samples: usize) -> Vec<u8> {
        let head = match language {
            Some(language) => json!({ "run": run, "language": language }),
            None => json!({ "run": run }),
        };
        frame(TAG_RUN, &run_payload(&head, &vec![0.1; samples]))
    }

    /// The warm-up's last entry in the log of a load with the live path.
    const WARM: &str = "finish";

    #[test]
    fn hello_names_the_protocol_the_engine_and_the_pace_of_the_updates() {
        let engine = FakeEngine::default();
        let written = Written::default();
        let footprint = || 0.0;
        worker(&engine, &written, &footprint).hello();
        assert_eq!(
            written.events(),
            vec![json!({
                "event": "hello", "protocol": 1, "sharplight": "0.6.0-fake+0123456789",
                "os": "osx-arm64", "update_ms": 100, "worker": "rust"
            })]
        );
    }

    #[test]
    fn auto_loads_on_the_graphics_card_and_warms_both_paths_with_a_second_of_silence() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[load()]);
        assert_eq!(
            served.log,
            [
                "devices metal",
                "load /models/nemotron.gguf on metal:0",
                "transcribe 16000 language=None",
                "begin language=None update_ms=100",
                "push 16000",
                "finish",
                "model dropped",
            ]
        );
        // The warm-up's own updates are told to nobody.
        assert_eq!(served.names(), ["loaded"]);
        let loaded = &served.events[0];
        assert_eq!(loaded["sharplight"], "0.6.0-fake+0123456789");
        assert_eq!(loaded["model"], MODEL);
        assert_eq!(loaded["provider"], "metal");
        assert_eq!(loaded["device"], "Apple M1 Pro (metal:0)");
        assert_eq!(loaded["recognizer"], "fake-recognizer");
        assert_eq!(loaded["footprint_mb"], 123.4);
        for time in ["load_ms", "prepare_ms", "live_ms"] {
            assert!(loaded[time].is_number(), "{time} in {loaded}");
        }
        assert!(served.result.is_ok());
    }

    #[test]
    fn a_load_for_whole_recordings_leaves_the_live_path_alone() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[load_whole("auto")]);
        assert_eq!(
            served.log,
            [
                "devices metal",
                "load /models/nemotron.gguf on metal:0",
                "transcribe 16000 language=None",
                "model dropped",
            ]
        );
        assert_eq!(served.events[0]["live_ms"], 0.0);
    }

    #[test]
    fn a_model_that_needs_a_language_is_warmed_up_with_one() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                warm_up_language: Some("en".to_string()),
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        let served = serve(&engine, &[load()]);
        assert!(
            served
                .log
                .contains(&"transcribe 16000 language=Some(\"en\")".to_string()),
            "{:?}",
            served.log
        );
        assert!(
            served
                .log
                .contains(&"begin language=Some(\"en\") update_ms=100".to_string()),
            "{:?}",
            served.log
        );
    }

    #[test]
    fn auto_goes_to_the_cpu_when_the_graphics_card_fails() {
        let engine = FakeEngine {
            broken: vec!["metal:0"],
            ..FakeEngine::default()
        };
        let served = serve(&engine, &[load_whole("auto")]);
        assert_eq!(
            served.log,
            [
                "devices metal",
                "load /models/nemotron.gguf on metal:0",
                "devices cpu",
                "load /models/nemotron.gguf on cpu:0",
                "transcribe 16000 language=None",
                "model dropped",
            ]
        );
        assert_eq!(served.events[0]["provider"], "cpu");
        assert_eq!(served.events[0]["device"], "CPU (cpu:0)");
    }

    #[test]
    fn auto_goes_to_the_cpu_without_trying_a_software_renderer_or_a_provider_that_isnt_there() {
        let llvmpipe = Device {
            id: "metal:0".to_string(),
            name: "llvmpipe".to_string(),
            kind: DeviceKind::Cpu,
        };
        for graphics in [
            Ok(vec![llvmpipe]),
            Ok(Vec::new()),
            Err("no loader".to_string()),
        ] {
            let engine = FakeEngine {
                providers: vec![("metal", graphics), ("cpu", Ok(vec![processor()]))],
                ..FakeEngine::default()
            };
            let served = serve(&engine, &[load_whole("auto")]);
            assert_eq!(
                served.log[..3],
                [
                    "devices metal",
                    "devices cpu",
                    "load /models/nemotron.gguf on cpu:0",
                ]
            );
            assert_eq!(served.events[0]["provider"], "cpu");
        }
    }

    #[test]
    fn a_warm_up_that_fails_is_its_providers_failure_and_lets_the_model_go() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                // No stream begins: the warm-up of the live path fails on
                // the graphics card, and on the CPU that takes over.
                begin_fails_from: Some(1),
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        let served = serve(&engine, &[load()]);
        assert_eq!(served.names(), ["error"]);
        assert_eq!(served.events[0]["request"], "L");
        let message = served.events[0]["message"].as_str().expect("a message");
        assert!(
            message.contains("metal: the stream didn't begin"),
            "{message}"
        );
        assert!(
            message.contains("cpu: the stream didn't begin"),
            "{message}"
        );
        // Each provider's model was let go again.
        assert_eq!(
            served
                .log
                .iter()
                .filter(|line| *line == "model dropped")
                .count(),
            2
        );
    }

    #[test]
    fn a_provider_asked_for_by_name_is_not_replaced_and_the_worker_goes_on() {
        let engine = FakeEngine {
            broken: vec!["metal:0"],
            ..FakeEngine::default()
        };
        let served = serve(&engine, &[load_whole("metal"), load_whole("cpu")]);
        assert_eq!(served.names(), ["error", "loaded"]);
        assert_eq!(
            served.events[0],
            json!({
                "event": "error", "request": "L",
                "message": "no provider loads the model (metal: the device failed)"
            })
        );
        assert_eq!(served.events[1]["provider"], "cpu");
        assert!(!served.log.contains(&"devices vulkan".to_string()));
    }

    #[test]
    fn a_load_that_names_no_provider_the_engine_has_says_what_was_tried() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[load_whole("vulkan")]);
        assert_eq!(
            served.events,
            vec![json!({
                "event": "error", "request": "L",
                "message": "no provider loads the model (vulkan: not available)"
            })]
        );
    }

    #[test]
    fn a_load_that_cant_be_read_is_refused_and_loads_nothing() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[frame(TAG_LOAD, br#"{"provider":"auto"}"#)]);
        assert_eq!(served.names(), ["error"]);
        assert_eq!(served.events[0]["request"], "L");
        assert!(served.log.is_empty(), "{:?}", served.log);
    }

    #[test]
    fn a_new_load_drops_the_stream_and_lets_the_model_go_before_it_loads() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[load(), begin(None), feed(512), load_whole("cpu")],
        );
        assert_eq!(
            served.names(),
            ["loaded", "begun", "update", "cancelled", "loaded"]
        );
        assert_eq!(
            served.asked_after(WARM),
            [
                "begin language=None update_ms=100",
                "push 512",
                "cancel",
                "model dropped",
                "devices cpu",
                "load /models/nemotron.gguf on cpu:0",
                "transcribe 16000 language=None",
                "model dropped",
            ]
        );
    }

    #[test]
    fn a_stream_tells_its_updates_and_ends_once_its_audio_is_decoded() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[load(), begin(Some("de")), feed(512), feed(512), end()],
        );
        assert_eq!(
            served.asked_after(WARM),
            [
                "begin language=Some(\"de\") update_ms=100",
                "push 512",
                "push 512",
                "finish",
                "model dropped",
            ]
        );
        assert_eq!(
            served.events[1..4],
            [
                json!({ "event": "begun", "stream": 1 }),
                json!({
                    "event": "update", "stream": 1, "kind": "partial", "text": " heard 512",
                    "end_s": 0.032, "received_s": 0.032
                }),
                json!({
                    "event": "update", "stream": 1, "kind": "partial", "text": " heard 1024",
                    "end_s": 0.064, "received_s": 0.064
                }),
            ]
        );
        assert_eq!(
            served.events[4],
            json!({
                "event": "update", "stream": 1, "kind": "final", "text": " all 1024",
                "end_s": 0.064, "received_s": 0.064
            })
        );
        let ended = &served.events[5];
        assert_eq!(ended["event"], "end");
        assert_eq!(ended["stream"], 1);
        assert_eq!(ended["updates"], 3);
        assert!(ended["ms"].is_number(), "{ended}");
        assert_eq!(ended["footprint_mb"], 123.4);
        assert_eq!(served.events.len(), 6);
    }

    #[test]
    fn a_dropped_stream_is_cancelled_without_confirming_the_rest() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[load(), begin(None), feed(512), reset(), feed(512)],
        );
        assert_eq!(served.names(), ["loaded", "begun", "update", "cancelled"]);
        let cancelled = &served.events[3];
        assert_eq!(
            (&cancelled["stream"], &cancelled["updates"]),
            (&json!(1), &json!(1))
        );
        // The audio after the reset belongs to no stream.
        assert_eq!(
            served.asked_after(WARM),
            [
                "begin language=None update_ms=100",
                "push 512",
                "cancel",
                "model dropped",
            ]
        );
    }

    #[test]
    fn a_second_begin_drops_the_first_stream_and_counts_on() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[load(), begin(None), begin(None), feed(512), end()],
        );
        assert_eq!(
            served.names(),
            [
                "loaded",
                "begun",
                "cancelled",
                "begun",
                "update",
                "update",
                "end"
            ]
        );
        assert_eq!(served.events[1]["stream"], 1);
        assert_eq!(served.events[2]["stream"], 1);
        assert_eq!(served.events[3]["stream"], 2);
        assert_eq!(served.events[4]["stream"], 2);
        assert_eq!(served.events[6]["stream"], 2);
    }

    #[test]
    fn a_stream_without_a_model_or_with_a_begin_that_cant_be_read_is_refused_and_not_counted() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[begin(None), load(), frame(TAG_BEGIN, b"de"), begin(None)],
        );
        assert_eq!(
            served.names(),
            ["error", "loaded", "error", "begun", "cancelled"]
        );
        assert_eq!(
            served.events[0],
            json!({ "event": "error", "request": "B", "message": "no model is loaded" })
        );
        assert_eq!(served.events[2]["request"], "B");
        assert_eq!(served.events[3], json!({ "event": "begun", "stream": 1 }));
    }

    #[test]
    fn audio_and_an_end_without_a_stream_are_passed_over() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[feed(512), end(), reset(), load(), feed(512), end()],
        );
        assert_eq!(served.names(), ["loaded"]);
        assert_eq!(served.asked_after(WARM), ["model dropped"]);
    }

    #[test]
    fn a_stream_that_breaks_says_so_once_takes_no_more_audio_and_still_ends() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                // The first push is the warm-up's, the second the stream's
                // first.
                push_fails_from: Some(3),
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        let served = serve(
            &engine,
            &[load(), begin(None), feed(512), feed(512), feed(512), end()],
        );
        assert_eq!(
            served.names(),
            ["loaded", "begun", "update", "error", "update", "end"]
        );
        assert_eq!(
            served.events[3],
            json!({ "event": "error", "stream": 1, "message": "the stream broke" })
        );
        assert_eq!(
            served.asked_after(WARM),
            [
                "begin language=None update_ms=100",
                "push 512",
                "push 512",
                "finish",
                "model dropped",
            ]
        );
    }

    #[test]
    fn a_stream_whose_rest_isnt_decoded_says_so_and_ends() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                finish_fails: true,
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        // Loaded without the live path: the warm-up would fail at its end.
        let served = serve(
            &engine,
            &[load_whole("auto"), begin(None), feed(512), end()],
        );
        assert_eq!(
            served.names(),
            ["loaded", "begun", "update", "error", "end"]
        );
        assert_eq!(
            served.events[3],
            json!({ "event": "error", "stream": 1, "message": "the rest wasn't decoded" })
        );
    }

    #[test]
    fn a_stream_the_engine_doesnt_begin_is_counted_said_begun_failed_and_ended() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                // The first beginning is the warm-up's.
                begin_fails_from: Some(2),
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        let served = serve(&engine, &[load(), begin(None), feed(512), end()]);
        assert_eq!(served.names(), ["loaded", "begun", "error", "end"]);
        assert_eq!(served.events[1], json!({ "event": "begun", "stream": 1 }));
        assert_eq!(
            served.events[2],
            json!({ "event": "error", "stream": 1, "message": "the stream didn't begin" })
        );
        assert_eq!(served.events[3]["stream"], 1);
        assert_eq!(served.events[3]["updates"], 0);
    }

    #[test]
    fn a_whole_recording_is_answered_with_its_text_under_its_number() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[load_whole("auto"), recording(7, Some("de"), 4000)],
        );
        assert_eq!(served.names(), ["loaded", "transcript"]);
        let transcript = &served.events[1];
        assert_eq!(transcript["run"], 7);
        // Passed on as it is, its whitespace included.
        assert_eq!(transcript["text"], " Guten Morgen.");
        assert!(transcript["ms"].is_number(), "{transcript}");
        assert_eq!(transcript["footprint_mb"], 123.4);
        assert!(transcript.get("language").is_none(), "{transcript}");
        assert_eq!(
            served.log[3..],
            ["transcribe 4000 language=Some(\"de\")", "model dropped"]
        );
    }

    #[test]
    fn a_language_is_told_only_when_the_request_named_none_and_the_model_found_one() {
        let told = |heard: Option<&str>, asked: Option<&str>| {
            let engine = FakeEngine {
                behaviour: Behaviour {
                    heard: heard.map(str::to_string),
                    ..Behaviour::default()
                },
                ..FakeEngine::default()
            };
            let served = serve(&engine, &[load_whole("auto"), recording(1, asked, 4000)]);
            served.events[1].get("language").cloned()
        };
        assert_eq!(told(Some("de"), None), Some(json!("de")));
        assert_eq!(told(Some("de"), Some("en")), None);
        assert_eq!(told(None, None), None);
        assert_eq!(told(Some(""), None), None);
    }

    #[test]
    fn a_recording_without_samples_is_answered_with_an_empty_text_without_running() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[load_whole("auto"), recording(3, None, 0)]);
        assert_eq!(
            served.events[1],
            json!({ "event": "transcript", "run": 3, "text": "", "ms": 0.0, "footprint_mb": 123.4 })
        );
        // Only the load's warm-up was transcribed.
        assert_eq!(
            served
                .log
                .iter()
                .filter(|line| line.starts_with("transcribe"))
                .count(),
            1
        );
    }

    #[test]
    fn a_run_is_refused_without_a_model_and_while_a_stream_runs_which_goes_on() {
        let engine = FakeEngine::default();
        let served = serve(
            &engine,
            &[
                recording(1, None, 4000),
                load(),
                begin(None),
                recording(2, None, 4000),
                feed(512),
                end(),
            ],
        );
        assert_eq!(
            served.names(),
            ["error", "loaded", "begun", "error", "update", "update", "end"]
        );
        assert_eq!(
            served.events[0],
            json!({ "event": "error", "request": "R", "run": 1, "message": "no model is loaded" })
        );
        assert_eq!(
            served.events[3],
            json!({ "event": "error", "request": "R", "run": 2, "message": "a stream is running" })
        );
    }

    #[test]
    fn a_run_that_fails_or_cant_be_read_is_answered_and_the_worker_goes_on() {
        let engine = FakeEngine {
            behaviour: Behaviour {
                // The first transcription is the load's warm-up; the second
                // one, the first run, fails, and so does every one after.
                transcribe_fails_from: Some(2),
                ..Behaviour::default()
            },
            ..FakeEngine::default()
        };
        let mut ragged = run_payload(&json!({ "run": 6 }), &[0.5]);
        ragged.push(0);
        let served = serve(
            &engine,
            &[
                load_whole("auto"),
                recording(5, None, 4000),
                frame(TAG_RUN, &ragged),
                frame(TAG_RUN, &[1, 0]),
                recording(8, None, 0),
            ],
        );
        assert_eq!(
            served.names(),
            ["loaded", "error", "error", "error", "transcript"]
        );
        assert_eq!(
            served.events[1],
            json!({ "event": "error", "request": "R", "run": 5, "message": "the model failed" })
        );
        assert_eq!(served.events[2]["run"], 6);
        // The number of a run that can't be read at all is not known.
        assert_eq!(served.events[3]["request"], "R");
        assert!(
            served.events[3].get("run").is_none(),
            "{}",
            served.events[3]
        );
        assert_eq!(served.events[4]["run"], 8);
    }

    #[test]
    fn an_unknown_request_is_said_and_passed_over() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[frame(b'Q', b"later"), load_whole("auto")]);
        assert_eq!(served.names(), ["error", "loaded"]);
        assert_eq!(
            served.events[0],
            json!({ "event": "error", "request": "Q", "message": "unknown request 'Q'" })
        );
    }

    #[test]
    fn the_end_of_the_input_drops_the_running_stream_and_lets_the_model_go() {
        let engine = FakeEngine::default();
        let served = serve(&engine, &[load(), begin(None), feed(512)]);
        assert_eq!(served.names(), ["loaded", "begun", "update", "cancelled"]);
        assert_eq!(
            served.asked_after(WARM),
            [
                "begin language=None update_ms=100",
                "push 512",
                "cancel",
                "model dropped",
            ]
        );
        assert!(served.result.is_ok());
    }

    #[test]
    fn a_frame_that_cant_be_one_ends_the_serving_with_an_error_and_drops_the_stream() {
        let engine = FakeEngine::default();
        let mut broken = vec![TAG_AUDIO];
        broken.extend_from_slice(&(-5i32).to_le_bytes());
        let served = serve(&engine, &[load(), begin(None), broken, feed(512)]);
        assert_eq!(served.names(), ["loaded", "begun", "cancelled"]);
        let error = served.result.expect_err("no frame");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn preparing_loads_the_model_warms_it_up_and_says_prepared() {
        let engine = FakeEngine::default();
        let written = Written::default();
        let footprint = || 55.5;
        let request = Load {
            model: PathBuf::from(MODEL),
            provider: "auto".to_string(),
            live: false,
        };
        worker(&engine, &written, &footprint)
            .prepare(&request)
            .expect("prepared");
        let events = written.events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["event"], "prepared");
        assert_eq!(events[0]["provider"], "metal");
        assert_eq!(events[0]["live_ms"], 0.0);
        assert_eq!(events[0]["footprint_mb"], 55.5);
        assert_eq!(
            engine.asked.borrow().log,
            [
                "devices metal",
                "load /models/nemotron.gguf on metal:0",
                "transcribe 16000 language=None",
                "model dropped",
            ]
        );
    }

    #[test]
    fn preparing_a_model_no_provider_loads_says_why_and_nothing_else() {
        let engine = FakeEngine {
            broken: vec!["metal:0", "cpu:0"],
            ..FakeEngine::default()
        };
        let written = Written::default();
        let footprint = || 0.0;
        let request = Load {
            model: PathBuf::from(MODEL),
            provider: "auto".to_string(),
            live: true,
        };
        let refused = worker(&engine, &written, &footprint)
            .prepare(&request)
            .expect_err("nothing loads it");
        assert_eq!(
            refused,
            "no provider loads the model (metal: the device failed; cpu: the device failed)"
        );
        assert!(written.events().is_empty());
    }

    #[test]
    fn info_lists_each_providers_devices_and_says_which_provider_isnt_there() {
        let engine = FakeEngine {
            providers: vec![("cpu", Ok(vec![processor()]))],
            ..FakeEngine::default()
        };
        let written = Written::default();
        let footprint = || 0.0;
        worker(&engine, &written, &footprint).info();
        assert_eq!(
            written.events(),
            vec![json!({
                "event": "info", "protocol": 1, "sharplight": "0.6.0-fake+0123456789",
                "os": "osx-arm64", "worker": "rust",
                "providers": { "metal_error": "not available", "cpu": ["CPU (cpu:0)"] }
            })]
        );
    }
}

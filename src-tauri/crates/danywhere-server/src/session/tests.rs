//! Tests of `session`, moved out of `session.rs` when it had grown past
//! 2000 lines (rule 7 of AGENTS.md).

use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use danywhere_core::dictation_context::WordReplacement;
use danywhere_core::post_process_job::{
    Job, JobContext, JobDone, JobFailure, JobMisheard, JobModel, JobPrompt, JobRequest,
    JobSelection,
};
use danywhere_core::prompt_frame::SelectionUse;
use danywhere_core::recognition::testing::RecordingRuns;
use danywhere_core::recognition::{RunEngine, RunError, RunRequest, RunText};
use danywhere_core::server_protocol::{
    audio_message, AudioHead, AudioKind, ClientMessage as App, ErrorCode, OfferedLlm, OfferedModel,
    OpId, PostProcessOffer, Refusal, ServerMessage as Server, UpdateKind, PROTOCOL,
};
use danywhere_core::settings::Secret;
use danywhere_core::speech_engine::testing::RecordingEngine;
use danywhere_core::speech_engine::{
    SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use crate::engines::{LiveRefused, RunDone, RunOutcome, RunRefused};
use crate::post_process::{
    JobEvent, JobEvents, JobFailed, NoPostProcessing, PostProcessing, TakenJob,
};

/// The tests of a post-processing, on the fake further down.
mod post_process;

/// The model that shows words while a recording runs.
const LIVE: &str = "nemotron-3.5-asr-streaming-0.6b";
/// The model that writes the text.
const TEXT: &str = "parakeet-ultra";
/// One second of audio, in samples.
const SECOND: usize = 16_000;

/// The server's engines on the core's fakes: some places for a live
/// stream, each a [`RecordingEngine`], and one [`RecordingRuns`] for the
/// text. A run is asked of the fake at once; a test may hold its result
/// back, as a run under way.
struct TestEngines {
    places: Vec<RecordingEngine>,
    taken: Arc<Mutex<Vec<bool>>>,
    runs: RecordingRuns,
    unavailable: AtomicBool,
    hold: AtomicBool,
    held: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl TestEngines {
    fn with_places(places: usize) -> Arc<Self> {
        Arc::new(Self {
            places: (0..places).map(|_| RecordingEngine::default()).collect(),
            taken: Arc::new(Mutex::new(vec![false; places])),
            runs: RecordingRuns::default(),
            unavailable: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            held: Mutex::new(Vec::new()),
        })
    }

    /// From now on a run's result waits for [`release_results`](Self::release_results).
    fn hold_results(&self) {
        self.hold.store(true, Ordering::SeqCst);
    }

    /// Hands out the results held back, in order; how many.
    fn release_results(&self) -> usize {
        let held = std::mem::take(&mut *self.held.lock().unwrap());
        let count = held.len();
        for deliver in held {
            deliver();
        }
        count
    }

    fn streams_begun(&self) -> usize {
        self.places.iter().map(|place| place.requests().len()).sum()
    }

    fn streams_ended(&self) -> usize {
        self.places.iter().map(RecordingEngine::ended).sum()
    }

    /// The samples of every run, in order.
    fn run_samples(&self) -> Vec<usize> {
        self.runs
            .runs()
            .iter()
            .map(|(samples, _)| *samples)
            .collect()
    }
}

impl Engines for TestEngines {
    fn offer(&self) -> Vec<OfferedModel> {
        vec![
            OfferedModel {
                id: LIVE.to_string(),
                live: true,
                whole: false,
            },
            OfferedModel {
                id: TEXT.to_string(),
                live: false,
                whole: true,
            },
        ]
    }

    fn begin_live(
        &self,
        model: &str,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Result<Box<dyn SpeechStream>, LiveRefused> {
        if model != LIVE {
            return Err(if model == TEXT {
                LiveRefused::NotLive
            } else {
                LiveRefused::UnknownModel
            });
        }
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(LiveRefused::Unavailable);
        }
        let mut taken = self.taken.lock().unwrap();
        let Some(index) = taken.iter().position(|taken| !taken) else {
            return Err(LiveRefused::Busy);
        };
        let engine = &self.places[index];
        if !engine.load(Path::new(model)) {
            return Err(LiveRefused::Unavailable);
        }
        let stream = engine
            .begin_stream(request, updates)
            .ok_or(LiveRefused::Unavailable)?;
        taken[index] = true;
        Ok(Box::new(Place {
            stream: Some(stream),
            taken: Arc::clone(&self.taken),
            index,
        }))
    }

    fn run(
        &self,
        model: &str,
        pcm: Vec<f32>,
        request: RunRequest,
        done: RunDone,
    ) -> Result<(), RunRefused> {
        if model != TEXT {
            return Err(if model == LIVE {
                RunRefused::NotWhole
            } else {
                RunRefused::UnknownModel
            });
        }
        let result = self
            .runs
            .run(&pcm, &request, Duration::from_secs(1))
            .map(|text| RunOutcome {
                text,
                ms: 7,
                engine: "fake",
            });
        if self.hold.load(Ordering::SeqCst) {
            self.held
                .lock()
                .unwrap()
                .push(Box::new(move || done(result)));
        } else {
            done(result);
        }
        Ok(())
    }
}

/// A live stream in one of the fake's places; dropping it frees the
/// place.
struct Place {
    stream: Option<Box<dyn SpeechStream>>,
    taken: Arc<Mutex<Vec<bool>>>,
    index: usize,
}

impl SpeechStream for Place {
    fn feed(&mut self, pcm: &[f32]) {
        if let Some(stream) = self.stream.as_mut() {
            stream.feed(pcm);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.stream = None;
        self.taken.lock().unwrap()[self.index] = false;
    }
}

fn limits() -> Limits {
    Limits {
        stream_seconds: 600,
        piece_seconds: 60,
        idle_seconds: 60,
        sessions_per_key: 2,
    }
}

/// A session with its engines, what it sent and the time it is told.
struct Rig {
    session: Session,
    engines: Arc<TestEngines>,
    received: UnboundedReceiver<Server>,
    now: Instant,
}

impl Rig {
    /// A session on a server that post-processes nothing.
    fn on(engines: Arc<TestEngines>, limits: Limits, label: &str) -> Self {
        Self::build(engines, Arc::new(NoPostProcessing), limits, 0, label)
    }

    /// A session on `engines` and on `post_processing`, which takes a
    /// post-processing's message of `request_bytes` at most (0: any).
    fn build(
        engines: Arc<TestEngines>,
        post_processing: Arc<dyn PostProcessing>,
        limits: Limits,
        request_bytes: u32,
        label: &str,
    ) -> Self {
        let (sender, received) = unbounded_channel();
        let now = Instant::now();
        let config = SessionConfig {
            server: "testserver".to_string(),
            version: "0.0.0".to_string(),
            limits,
            max_operations: 4,
            post_process_request_bytes: request_bytes,
            label: label.to_string(),
        };
        let session = Session::new(
            engines.clone(),
            post_processing,
            config,
            Outbox::new(sender),
            now,
        );
        Self {
            session,
            engines,
            received,
            now,
        }
    }

    /// A session on a server that post-processes, its `hello` taken
    /// already, and the server's post-processing.
    fn post_processing(request_bytes: u32, label: &str) -> (Self, Arc<TestPostProcessing>) {
        let fake = TestPostProcessing::new();
        let mut rig = Self::build(
            TestEngines::with_places(1),
            fake.clone(),
            limits(),
            request_bytes,
            label,
        );
        rig.got();
        (rig, fake)
    }

    /// A session on one live place, its `hello` taken already.
    fn new() -> Self {
        let mut rig = Self::on(TestEngines::with_places(1), limits(), "test");
        rig.got();
        rig
    }

    fn say(&mut self, message: App) {
        self.session.on_text(&message.to_json(), self.now);
    }

    /// A binary message with `samples` of audio for operation `id`.
    fn audio(&mut self, kind: AudioKind, id: OpId, samples: usize) {
        let message = audio_message(AudioHead { kind, id }, &vec![0.25; samples]);
        self.session.on_binary(&message, self.now);
    }

    /// What the session sent since the last look.
    fn got(&mut self) -> Vec<Server> {
        let mut got = Vec::new();
        while let Ok(message) = self.received.try_recv() {
            got.push(message);
        }
        got
    }

    /// A tick `seconds` later.
    fn later(&mut self, seconds: u64) -> Verdict {
        self.now += Duration::from_secs(seconds);
        self.session.on_tick(self.now)
    }
}

fn nothing() -> Vec<Server> {
    Vec::new()
}

fn begin(id: OpId, preview: bool, text: bool) -> App {
    App::StreamBegin {
        id,
        preview_model: preview.then(|| LIVE.to_string()),
        text_model: text.then(|| TEXT.to_string()),
        language: Some("de".to_string()),
    }
}

fn cut(id: OpId, piece: u32, end: usize) -> App {
    App::StreamCut {
        id,
        piece,
        end: end as u64,
    }
}

fn end(id: OpId) -> App {
    App::StreamEnd { id, piece: None }
}

fn run(id: OpId) -> App {
    App::Run {
        id,
        model: TEXT.to_string(),
        language: None,
    }
}

fn begun(id: OpId, preview: bool) -> Server {
    Server::StreamBegun { id, preview }
}

/// The answer to a piece the fake ran without being told what to say.
fn piece_done(id: OpId, piece: u32) -> Server {
    Server::PieceDone {
        id,
        piece,
        text: RecordingRuns::TEXT.to_string(),
        language: None,
        ms: 7,
        engine: "fake".to_string(),
    }
}

fn run_done(id: OpId) -> Server {
    Server::RunDone {
        id,
        text: RecordingRuns::TEXT.to_string(),
        language: None,
        ms: 7,
        engine: "fake".to_string(),
    }
}

fn refused(code: ErrorCode, id: OpId) -> Server {
    Server::Error { code, id: Some(id) }
}

#[test]
fn a_session_begins_with_hello_the_offer_and_the_limits() {
    let mut rig = Rig::on(TestEngines::with_places(1), limits(), "hello");
    let offer = rig.engines.offer();
    assert_eq!(
        rig.got(),
        vec![Server::Hello {
            protocol: PROTOCOL,
            server: "testserver".to_string(),
            version: "0.0.0".to_string(),
            models: offer,
            limits: limits(),
            post_process: PostProcessOffer::default(),
        }]
    );
}

fn job(text: &str) -> Job {
    Job {
        text: text.to_string(),
        ..Job::default()
    }
}

fn own_model() -> JobModel {
    JobModel::Own {
        id: "gemma-4-12b".to_string(),
    }
}

fn forwarded_model() -> JobModel {
    JobModel::Forwarded {
        provider: "anthropic".to_string(),
        model: "claude-haiku-5-5".to_string(),
        api_key: Secret::new("sk-ant-secret"),
    }
}

fn not_post_processed(id: OpId, code: ErrorCode) -> Server {
    Server::PostProcessFailed {
        id,
        code,
        reason: None,
        status: None,
    }
}

#[test]
fn a_server_that_post_processes_nothing_answers_every_job_with_why_not() {
    let mut rig = Rig::new();
    rig.say(App::PostProcess {
        id: 1,
        model: own_model(),
        requires: Vec::new(),
        job: job("heute ist ein schöner tag"),
    });
    rig.say(App::PostProcess {
        id: 2,
        model: forwarded_model(),
        requires: Vec::new(),
        job: job("heute ist ein schöner tag"),
    });
    rig.say(App::PostProcessWarm {
        id: 3,
        model: own_model(),
        requires: Vec::new(),
        job: job(""),
    });
    // What the job needs of a later build comes before its model.
    rig.say(App::PostProcess {
        id: 4,
        model: own_model(),
        requires: vec!["selection_ranges".to_string()],
        job: job("heute ist ein schöner tag"),
    });
    assert_eq!(
        rig.got(),
        vec![
            not_post_processed(1, ErrorCode::UnknownModel),
            not_post_processed(2, ErrorCode::NotForwarded),
            not_post_processed(3, ErrorCode::UnknownModel),
            not_post_processed(4, ErrorCode::UnmetRequirement),
        ]
    );
    // None of them became an operation: the numbers are free, and the
    // session goes on.
    rig.say(App::PostProcess {
        id: 1,
        model: own_model(),
        requires: Vec::new(),
        job: job("noch einmal"),
    });
    rig.say(App::Cancel { id: 2 });
    rig.say(App::Ping { id: 9 });
    assert_eq!(
        rig.got(),
        vec![
            not_post_processed(1, ErrorCode::UnknownModel),
            Server::Pong { id: 9 },
        ]
    );
}

/// The model of its own the fake server post-processes with
/// ([`own_model`]).
const LLM: &str = "gemma-4-12b";
/// The provider the fake server hands jobs on to ([`forwarded_model`]).
const PROVIDER: &str = "anthropic";

/// A job or a warm-up as the server's post-processing was handed it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Handed {
    warm: bool,
    model: JobModel,
    job: Job,
}

/// The server's post-processing as a fake: it takes what its offer names,
/// keeps each job's sink for the test to say what becomes of the job, and
/// notes what was cancelled. No thread: a test tells a job what a thread of
/// the queue would.
#[derive(Default)]
struct TestPostProcessing {
    /// What the next job is refused with though the offer names its model:
    /// a queue that is full.
    refuse_next: Mutex<Option<ErrorCode>>,
    /// What the next job is told while it is handed in.
    tell_next: Mutex<Option<JobEvent>>,
    handed: Mutex<Vec<(Handed, JobEvents)>>,
    /// The jobs that were cancelled, each by its place among the handed
    /// ones, in the order of the cancels.
    cancelled: Arc<Mutex<Vec<usize>>>,
}

impl TestPostProcessing {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The next job is refused with `code`.
    fn refuse_next(&self, code: ErrorCode) {
        *self.refuse_next.lock().unwrap() = Some(code);
    }

    /// The next job is told `event` while it is handed in.
    fn tell_next(&self, event: JobEvent) {
        *self.tell_next.lock().unwrap() = Some(event);
    }

    /// What was handed in, in order.
    fn handed(&self) -> Vec<Handed> {
        let handed = self.handed.lock().unwrap();
        handed.iter().map(|(job, _)| job.clone()).collect()
    }

    /// Tells the job handed in as number `index` what becomes of it.
    fn tell(&self, index: usize, event: JobEvent) {
        let mut handed = self.handed.lock().unwrap();
        (handed[index].1)(event);
    }

    fn cancelled(&self) -> Vec<usize> {
        self.cancelled.lock().unwrap().clone()
    }

    fn take(
        &self,
        warm: bool,
        model: &JobModel,
        job: Job,
        mut events: JobEvents,
    ) -> Result<TakenJob, ErrorCode> {
        if !self.offer().takes(model) {
            return Err(match model {
                JobModel::Own { .. } => ErrorCode::UnknownModel,
                JobModel::Forwarded { .. } => ErrorCode::NotForwarded,
            });
        }
        if let Some(code) = self.refuse_next.lock().unwrap().take() {
            return Err(code);
        }
        if let Some(event) = self.tell_next.lock().unwrap().take() {
            events(event);
        }
        let mut handed = self.handed.lock().unwrap();
        let index = handed.len();
        let job = Handed {
            warm,
            model: model.clone(),
            job,
        };
        handed.push((job, events));
        let cancelled = Arc::clone(&self.cancelled);
        Ok(TakenJob::new(move || cancelled.lock().unwrap().push(index)))
    }
}

impl PostProcessing for TestPostProcessing {
    fn offer(&self) -> PostProcessOffer {
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: LLM.to_string(),
            }],
            forwards: vec![PROVIDER.to_string()],
            queue: 8,
            request_bytes: 262_144,
            knows: PostProcessOffer::known_requirements(),
        }
    }

    fn run(&self, model: &JobModel, job: Job, events: JobEvents) -> Result<TakenJob, ErrorCode> {
        self.take(false, model, job, events)
    }

    fn warm(&self, model: &JobModel, job: Job, events: JobEvents) -> Result<TakenJob, ErrorCode> {
        self.take(true, model, job, events)
    }
}

fn post_process(id: OpId, model: JobModel, text: &str) -> App {
    App::PostProcess {
        id,
        model,
        requires: Vec::new(),
        job: job(text),
    }
}

fn warm_up(id: OpId, model: JobModel) -> App {
    App::PostProcessWarm {
        id,
        model,
        requires: Vec::new(),
        job: job(""),
    }
}

/// What a job that went well gives.
fn result(text: &str) -> JobDone {
    JobDone {
        text: text.to_string(),
        request: JobRequest {
            system: Some("Correct the punctuation.".to_string()),
            user: "<transcript>…</transcript>".to_string(),
        },
        prompt: "Correct the punctuation.".to_string(),
        effort_refused: false,
        waited_ms: 1200,
        ms: 3400,
    }
}

fn post_processed(id: OpId, text: &str) -> Server {
    Server::PostProcessDone {
        id,
        result: result(text),
    }
}

/// The last event of a job that gave nothing.
fn failed(code: ErrorCode, reason: Option<JobFailure>, status: Option<u16>) -> JobEvent {
    JobEvent::Failed(JobFailed {
        code,
        reason,
        status,
        waited_ms: 0,
        ms: 12,
    })
}

fn none_cancelled() -> Vec<usize> {
    Vec::new()
}

#[test]
fn a_model_the_server_does_not_offer_is_an_error_and_never_another_model() {
    let mut rig = Rig::new();
    rig.say(App::StreamBegin {
        id: 1,
        preview_model: Some("whisper-small".to_string()),
        text_model: Some(TEXT.to_string()),
        language: None,
    });
    rig.say(App::StreamBegin {
        id: 2,
        preview_model: Some(LIVE.to_string()),
        text_model: Some("canary-1b-v2".to_string()),
        language: None,
    });
    rig.say(App::Run {
        id: 3,
        model: "whisper-large-v3-turbo".to_string(),
        language: None,
    });
    rig.audio(AudioKind::Run, 3, SECOND);
    assert_eq!(
        rig.got(),
        vec![
            refused(ErrorCode::UnknownModel, 1),
            refused(ErrorCode::UnknownModel, 2),
            Server::RunFailed {
                id: 3,
                code: ErrorCode::UnknownModel
            },
        ]
    );
    assert_eq!(rig.engines.streams_begun(), 0);
    assert!(rig.engines.runs.runs().is_empty());
}

#[test]
fn a_model_is_asked_only_for_what_it_offers() {
    let mut rig = Rig::new();
    rig.say(App::StreamBegin {
        id: 1,
        preview_model: Some(TEXT.to_string()),
        text_model: None,
        language: None,
    });
    rig.say(App::StreamBegin {
        id: 2,
        preview_model: None,
        text_model: Some(LIVE.to_string()),
        language: None,
    });
    rig.say(App::Run {
        id: 3,
        model: LIVE.to_string(),
        language: None,
    });
    rig.say(App::StreamBegin {
        id: 4,
        preview_model: None,
        text_model: None,
        language: None,
    });
    assert_eq!(
        rig.got(),
        vec![
            refused(ErrorCode::ModelNotLive, 1),
            refused(ErrorCode::ModelNotWhole, 2),
            Server::RunFailed {
                id: 3,
                code: ErrorCode::ModelNotWhole
            },
            refused(ErrorCode::NoModel, 4),
        ]
    );
    assert_eq!(rig.engines.streams_begun(), 0);
    assert!(rig.engines.runs.runs().is_empty());
}

#[test]
fn a_stream_with_a_preview_model_passes_the_engines_words_on() {
    let mut rig = Rig::new();
    rig.say(begin(1, true, false));
    assert_eq!(rig.got(), vec![begun(1, true)]);

    rig.audio(AudioKind::Stream, 1, SECOND / 2);
    assert!(rig.engines.places[0].report(StreamUpdate::Partial(" Heute ist".to_string())));
    rig.audio(AudioKind::Stream, 1, SECOND / 2);
    assert!(rig.engines.places[0].report(StreamUpdate::Final(" Heute".to_string())));
    assert_eq!(
        rig.got(),
        vec![
            Server::StreamUpdate {
                id: 1,
                kind: UpdateKind::Partial,
                text: " Heute ist".to_string(),
                received_s: 0.5
            },
            Server::StreamUpdate {
                id: 1,
                kind: UpdateKind::Final,
                text: " Heute".to_string(),
                received_s: 1.0
            },
        ]
    );
    assert_eq!(rig.engines.places[0].loads(), vec![PathBuf::from(LIVE)]);
    assert_eq!(
        rig.engines.places[0].requests(),
        vec![StreamRequest {
            language: Some("de".to_string())
        }]
    );
    assert_eq!(rig.engines.places[0].samples(), SECOND);

    // Without a model for the text nothing is run at the end.
    rig.say(end(1));
    assert_eq!(rig.got(), vec![Server::StreamEnded { id: 1 }]);
    assert_eq!(rig.engines.places[0].ended(), 1);
    assert!(rig.engines.runs.runs().is_empty());
}

#[test]
fn a_stream_with_a_text_model_runs_each_piece_from_the_last_cut_to_its_end() {
    let mut rig = Rig::new();
    rig.say(begin(1, false, true));
    assert_eq!(rig.got(), vec![begun(1, false)]);

    rig.audio(AudioKind::Stream, 1, 3 * SECOND);
    // The cut is certain only once audio after it has arrived: the
    // third second stays for the next piece.
    rig.say(cut(1, 0, 2 * SECOND));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.say(cut(1, 1, 5 * SECOND));
    assert_eq!(rig.got(), vec![piece_done(1, 0), piece_done(1, 1)]);
    let german = RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    };
    assert_eq!(
        rig.engines.runs.runs(),
        vec![(2 * SECOND, german.clone()), (3 * SECOND, german)]
    );
    // No place for a live stream is taken without a preview.
    assert_eq!(rig.engines.streams_begun(), 0);
}

#[test]
fn the_end_of_a_stream_runs_what_is_left_and_ends_once_every_piece_is_answered() {
    let mut rig = Rig::new();
    rig.engines.hold_results();
    rig.say(begin(1, true, true));
    rig.audio(AudioKind::Stream, 1, 4 * SECOND);
    rig.say(cut(1, 0, 3 * SECOND));
    rig.say(end(1));
    // The preview has ended with the audio; both pieces are under way.
    assert_eq!(rig.got(), vec![begun(1, true)]);
    assert_eq!(rig.engines.streams_ended(), 1);
    assert_eq!(rig.engines.places[0].samples(), 4 * SECOND);

    assert_eq!(rig.engines.release_results(), 2);
    assert_eq!(
        rig.got(),
        vec![
            piece_done(1, 0),
            piece_done(1, 1),
            Server::StreamEnded { id: 1 }
        ]
    );
    assert_eq!(rig.engines.run_samples(), vec![3 * SECOND, SECOND]);
}

#[test]
fn the_last_piece_has_the_number_the_app_gives_it_and_an_empty_rest_is_no_piece() {
    let mut rig = Rig::new();
    rig.say(begin(1, false, true));
    rig.audio(AudioKind::Stream, 1, SECOND);
    rig.say(App::StreamEnd {
        id: 1,
        piece: Some(7),
    });
    rig.say(begin(2, false, true));
    rig.audio(AudioKind::Stream, 2, SECOND);
    rig.say(cut(2, 0, SECOND));
    rig.say(end(2));
    assert_eq!(
        rig.got(),
        vec![
            begun(1, false),
            piece_done(1, 7),
            Server::StreamEnded { id: 1 },
            begun(2, false),
            piece_done(2, 0),
            Server::StreamEnded { id: 2 },
        ]
    );
    assert_eq!(rig.engines.run_samples(), vec![SECOND, SECOND]);
}

#[test]
fn a_cut_before_the_last_one_or_after_the_audio_received_fails_its_piece_alone() {
    let mut rig = Rig::new();
    let bad = |piece| Server::PieceFailed {
        id: 1,
        piece,
        code: ErrorCode::BadCut,
    };
    rig.say(begin(1, false, true));
    rig.audio(AudioKind::Stream, 1, 4 * SECOND);
    rig.say(cut(1, 0, 2 * SECOND));
    // Nothing since the last cut, before it, after the audio received.
    rig.say(cut(1, 1, 2 * SECOND));
    rig.say(cut(1, 2, SECOND));
    rig.say(cut(1, 3, 5 * SECOND));
    // The stream goes on.
    rig.say(cut(1, 4, 4 * SECOND));
    assert_eq!(
        rig.got(),
        vec![
            begun(1, false),
            piece_done(1, 0),
            bad(1),
            bad(2),
            bad(3),
            piece_done(1, 4)
        ]
    );
    assert_eq!(rig.engines.run_samples(), vec![2 * SECOND, 2 * SECOND]);

    // A stream without a model for the text has nothing to cut.
    rig.say(begin(2, true, false));
    rig.audio(AudioKind::Stream, 2, SECOND);
    rig.say(cut(2, 0, SECOND));
    assert_eq!(
        rig.got(),
        vec![
            begun(2, true),
            Server::PieceFailed {
                id: 2,
                piece: 0,
                code: ErrorCode::BadCut
            }
        ]
    );
}

#[test]
fn a_run_takes_one_binary_message_and_answers_with_its_text() {
    let mut rig = Rig::new();
    rig.engines.runs.answer_run(Ok(RunText {
        text: "Guten Morgen.".to_string(),
        language: Some("de".to_string()),
    }));
    rig.say(run(5));
    assert_eq!(rig.got(), nothing());
    rig.audio(AudioKind::Run, 5, 7 * SECOND);
    // A second binary message for the same run is dropped.
    rig.audio(AudioKind::Run, 5, SECOND);
    assert_eq!(
        rig.got(),
        vec![Server::RunDone {
            id: 5,
            text: "Guten Morgen.".to_string(),
            language: Some("de".to_string()),
            ms: 7,
            engine: "fake".to_string(),
        }]
    );
    assert_eq!(
        rig.engines.runs.runs(),
        vec![(7 * SECOND, RunRequest::default())]
    );
}

#[test]
fn a_piece_or_a_run_the_engine_fails_is_answered_with_its_code_and_the_stream_goes_on() {
    let mut rig = Rig::new();
    rig.engines.runs.answer_run(Err(RunError::Failed(
        "the helper process ended".to_string(),
    )));
    rig.say(begin(1, false, true));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.say(cut(1, 0, SECOND));
    rig.say(cut(1, 1, 2 * SECOND));
    rig.engines
        .runs
        .answer_run(Err(RunError::Failed("it took too long".to_string())));
    rig.say(run(2));
    rig.audio(AudioKind::Run, 2, SECOND);
    assert_eq!(
        rig.got(),
        vec![
            begun(1, false),
            Server::PieceFailed {
                id: 1,
                piece: 0,
                code: ErrorCode::EngineFailed
            },
            piece_done(1, 1),
            Server::RunFailed {
                id: 2,
                code: ErrorCode::EngineFailed
            },
        ]
    );
}

#[test]
fn a_cancel_drops_a_stream_at_once_and_a_piece_under_way_is_finished_and_its_text_dropped() {
    let mut rig = Rig::new();
    rig.engines.hold_results();
    rig.say(begin(1, true, true));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.say(cut(1, 0, SECOND));
    rig.say(App::Cancel { id: 1 });
    assert_eq!(
        rig.engines.streams_ended(),
        1,
        "the preview's stream ends with the cancel"
    );
    // Audio and words still on their way are dropped in silence.
    rig.audio(AudioKind::Stream, 1, SECOND);
    assert!(!rig.engines.places[0].report(StreamUpdate::Partial(" zu spät".to_string())));
    assert_eq!(rig.engines.places[0].samples(), 2 * SECOND);
    // The piece was handed over and is run to its end: no engine is
    // stopped for a cancel. Its text goes nowhere.
    assert_eq!(rig.engines.run_samples(), vec![SECOND]);
    assert_eq!(rig.engines.release_results(), 1);
    assert_eq!(rig.got(), vec![begun(1, true)]);
    // A cancel of what is gone, or never was, is nothing.
    rig.say(App::Cancel { id: 1 });
    rig.say(App::Cancel { id: 99 });
    assert_eq!(rig.got(), nothing());
}

#[test]
fn a_cancelled_run_is_finished_by_the_engine_and_its_text_dropped() {
    let mut rig = Rig::new();
    rig.engines.hold_results();
    rig.say(run(1));
    rig.audio(AudioKind::Run, 1, SECOND);
    rig.say(App::Cancel { id: 1 });
    assert_eq!(rig.engines.release_results(), 1);
    assert_eq!(rig.got(), nothing());
    // Its number is free again.
    rig.say(run(1));
    rig.audio(AudioKind::Run, 1, 2 * SECOND);
    assert_eq!(rig.engines.release_results(), 1);
    assert_eq!(rig.got(), vec![run_done(1)]);
    assert_eq!(rig.engines.run_samples(), vec![SECOND, 2 * SECOND]);
}

#[test]
fn when_every_live_place_is_taken_the_stream_is_refused_and_its_text_still_comes() {
    let engines = TestEngines::with_places(1);
    let mut first = Rig::on(engines.clone(), limits(), "first");
    let mut second = Rig::on(engines.clone(), limits(), "second");
    first.got();
    second.got();

    first.say(begin(1, true, false));
    second.say(begin(1, true, true));
    assert_eq!(
        second.got(),
        vec![
            Server::StreamRefused {
                id: 1,
                reason: Refusal::LiveBusy
            },
            begun(1, false)
        ]
    );
    second.audio(AudioKind::Stream, 1, SECOND);
    second.say(end(1));
    assert_eq!(
        second.got(),
        vec![piece_done(1, 0), Server::StreamEnded { id: 1 }]
    );
    // None of it went to the place the other session holds.
    assert_eq!(engines.places[0].samples(), 0);

    // Without a model for the text nothing is left of a refused stream.
    second.say(begin(2, true, false));
    assert_eq!(
        second.got(),
        vec![Server::StreamRefused {
            id: 2,
            reason: Refusal::LiveBusy
        }]
    );
    second.audio(AudioKind::Stream, 2, SECOND);
    second.say(end(2));
    assert_eq!(second.got(), vec![refused(ErrorCode::UnknownOperation, 2)]);

    // The place is free again once its stream has ended.
    first.say(end(1));
    second.say(begin(3, true, false));
    assert_eq!(second.got(), vec![begun(3, true)]);
}

#[test]
fn a_preview_that_cannot_run_is_refused_with_its_reason() {
    let mut rig = Rig::new();
    rig.engines.unavailable.store(true, Ordering::SeqCst);
    rig.say(begin(1, true, true));
    assert_eq!(
        rig.got(),
        vec![
            Server::StreamRefused {
                id: 1,
                reason: Refusal::LiveUnavailable
            },
            begun(1, false)
        ]
    );
}

#[test]
fn a_stream_longer_than_the_limit_is_dropped_with_its_code() {
    let short = Limits {
        stream_seconds: 3,
        ..limits()
    };
    let mut rig = Rig::on(TestEngines::with_places(1), short, "long stream");
    rig.got();
    rig.say(begin(1, true, false));
    // Exactly the limit is within it.
    rig.audio(AudioKind::Stream, 1, 3 * SECOND);
    assert_eq!(rig.got(), vec![begun(1, true)]);
    rig.audio(AudioKind::Stream, 1, 1);
    assert_eq!(rig.got(), vec![refused(ErrorCode::StreamTooLong, 1)]);
    assert_eq!(rig.engines.streams_ended(), 1);
    rig.say(end(1));
    assert_eq!(rig.got(), vec![refused(ErrorCode::UnknownOperation, 1)]);
}

#[test]
fn a_piece_longer_than_the_limit_is_refused_in_a_stream_and_as_a_run() {
    let short = Limits {
        piece_seconds: 2,
        ..limits()
    };
    let mut rig = Rig::on(TestEngines::with_places(1), short, "long piece");
    rig.got();
    rig.say(begin(1, false, true));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.say(cut(1, 0, 2 * SECOND));
    // More audio after the last cut than a piece may hold.
    rig.audio(AudioKind::Stream, 1, 2 * SECOND + 1);
    rig.say(run(2));
    rig.audio(AudioKind::Run, 2, 2 * SECOND + 1);
    rig.say(run(3));
    rig.audio(AudioKind::Run, 3, 2 * SECOND);
    assert_eq!(
        rig.got(),
        vec![
            begun(1, false),
            piece_done(1, 0),
            refused(ErrorCode::PieceTooLong, 1),
            Server::RunFailed {
                id: 2,
                code: ErrorCode::PieceTooLong
            },
            run_done(3),
        ]
    );
    assert_eq!(rig.engines.run_samples(), vec![2 * SECOND, 2 * SECOND]);
}

#[test]
fn a_number_in_use_and_more_operations_than_a_session_may_have_are_refused() {
    let mut rig = Rig::new();
    // Four runs that wait for their audio: as many as a session may
    // have open.
    for id in 1..=4 {
        rig.say(run(id));
    }
    rig.say(run(4));
    rig.say(begin(5, false, true));
    assert_eq!(
        rig.got(),
        vec![
            refused(ErrorCode::DuplicateOperation, 4),
            refused(ErrorCode::TooManyOperations, 5)
        ]
    );
    // One that has ended makes room.
    rig.say(App::Cancel { id: 1 });
    rig.say(begin(5, false, true));
    assert_eq!(rig.got(), vec![begun(5, false)]);
    // So does one that was answered.
    rig.audio(AudioKind::Run, 2, SECOND);
    rig.say(run(6));
    assert_eq!(rig.got(), vec![run_done(2)]);
}

#[test]
fn a_session_without_a_message_ends_as_idle() {
    let mut rig = Rig::new();
    assert_eq!(rig.later(59), Verdict::Open);
    // A sign of life keeps it.
    rig.say(App::Ping { id: 1 });
    assert_eq!(rig.later(59), Verdict::Open);
    // So does an operation's audio, however long the operation runs.
    rig.say(begin(2, false, true));
    for _ in 0..10 {
        assert_eq!(rig.later(59), Verdict::Open);
        rig.audio(AudioKind::Stream, 2, SECOND);
    }
    rig.say(App::Cancel { id: 2 });
    assert_eq!(rig.got(), vec![Server::Pong { id: 1 }, begun(2, false)]);
    assert_eq!(rig.later(59), Verdict::Open);
    assert_eq!(rig.later(1), Verdict::Close);
    assert_eq!(
        rig.got(),
        vec![Server::Error {
            code: ErrorCode::Idle,
            id: None
        }]
    );
    // What has ended stays ended, and says nothing more.
    assert_eq!(rig.later(1), Verdict::Close);
    rig.say(App::Ping { id: 2 });
    assert_eq!(rig.got(), nothing());
}

#[test]
fn a_session_that_went_silent_with_a_stream_open_ends_and_frees_its_place() {
    // A connection that died without closing (a network that dropped):
    // its stream is open, and nothing comes any more.
    let engines = TestEngines::with_places(1);
    let mut rig = Rig::on(engines.clone(), limits(), "silent");
    rig.got();
    rig.say(begin(1, true, true));
    rig.audio(AudioKind::Stream, 1, SECOND);
    assert_eq!(rig.got(), vec![begun(1, true)]);
    assert_eq!(rig.later(59), Verdict::Open);
    assert_eq!(rig.later(1), Verdict::Close);
    assert_eq!(
        rig.got(),
        vec![Server::Error {
            code: ErrorCode::Idle,
            id: None
        }]
    );
    assert_eq!(engines.streams_ended(), 1);
    // Its place is free for another session.
    let mut next = Rig::on(engines.clone(), limits(), "next");
    next.got();
    next.say(begin(1, true, false));
    assert_eq!(next.got(), vec![begun(1, true)]);
}

#[test]
fn a_session_that_went_silent_with_a_run_open_ends_too() {
    let mut rig = Rig::new();
    // A run that waits for its audio, which never comes.
    rig.say(run(1));
    assert_eq!(rig.later(59), Verdict::Open);
    assert_eq!(rig.later(1), Verdict::Close);
    assert_eq!(
        rig.got(),
        vec![Server::Error {
            code: ErrorCode::Idle,
            id: None
        }]
    );
}

#[test]
fn when_the_connection_ends_nothing_of_the_session_is_left_open() {
    let engines = TestEngines::with_places(1);
    let mut rig = Rig::on(engines.clone(), limits(), "gone");
    rig.got();
    engines.hold_results();
    rig.say(begin(1, true, true));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.say(cut(1, 0, SECOND));
    rig.say(run(2));
    rig.audio(AudioKind::Run, 2, SECOND);
    assert_eq!(rig.got(), vec![begun(1, true)]);

    rig.session.close();
    assert_eq!(engines.streams_begun(), 1);
    assert_eq!(engines.streams_ended(), 1);
    // Its place is free for another session.
    let mut next = Rig::on(engines.clone(), limits(), "next");
    next.got();
    next.say(begin(1, true, false));
    assert_eq!(next.got(), vec![begun(1, true)]);
    // What was under way is finished and goes nowhere, and a session
    // that has ended takes nothing more.
    assert_eq!(engines.release_results(), 2);
    rig.say(App::Ping { id: 3 });
    rig.audio(AudioKind::Stream, 1, SECOND);
    assert_eq!(rig.got(), nothing());
    assert_eq!(rig.later(1), Verdict::Close);
}

#[test]
fn a_session_that_is_dropped_ends_its_streams_too() {
    let mut rig = Rig::new();
    rig.say(begin(1, true, false));
    let Rig {
        session, engines, ..
    } = rig;
    assert_eq!(engines.streams_ended(), 0);
    drop(session);
    assert_eq!(engines.streams_ended(), 1);
}

#[test]
fn what_is_no_message_is_answered_with_its_code_and_the_session_goes_on() {
    let mut rig = Rig::new();
    let now = rig.now;
    let bad = |code| Server::Error { code, id: None };
    rig.session.on_text("not json", now);
    rig.session
        .on_text(r#"{"type":"translate","id":1,"job":{}}"#, now);
    // Less than a head, and a kind of audio nobody knows.
    rig.session.on_binary(&[1, 2, 3], now);
    rig.session.on_binary(&[9, 1, 0, 0, 0, 0, 0], now);
    rig.say(begin(1, true, false));
    // Half a sample.
    rig.session.on_binary(&[1, 1, 0, 0, 0, 7], now);
    rig.say(App::Ping { id: 3 });
    assert_eq!(
        rig.got(),
        vec![
            bad(ErrorCode::BadMessage),
            bad(ErrorCode::UnknownMessage),
            bad(ErrorCode::BadAudio),
            bad(ErrorCode::BadAudio),
            begun(1, true),
            refused(ErrorCode::BadAudio, 1),
            Server::Pong { id: 3 },
        ]
    );
}

#[test]
fn audio_for_no_open_operation_is_dropped_in_silence() {
    let mut rig = Rig::new();
    rig.audio(AudioKind::Stream, 9, SECOND);
    rig.audio(AudioKind::Run, 9, SECOND);
    // A stream's audio for a run, and a run's for a stream.
    rig.say(run(1));
    rig.audio(AudioKind::Stream, 1, SECOND);
    rig.say(begin(2, true, true));
    rig.audio(AudioKind::Run, 2, SECOND);
    assert_eq!(rig.got(), vec![begun(2, true)]);
    assert!(rig.engines.runs.runs().is_empty());
    assert_eq!(rig.engines.places[0].samples(), 0);
}

#[test]
fn a_cut_or_an_end_for_no_open_stream_is_an_error_with_its_code() {
    let mut rig = Rig::new();
    rig.say(cut(9, 0, SECOND));
    rig.say(end(9));
    // A run is no stream.
    rig.say(run(1));
    rig.say(cut(1, 0, SECOND));
    // A stream that has ended takes no cut and no second end.
    rig.engines.hold_results();
    rig.say(begin(2, false, true));
    rig.audio(AudioKind::Stream, 2, 2 * SECOND);
    rig.say(end(2));
    rig.say(cut(2, 1, SECOND));
    rig.say(end(2));
    assert_eq!(
        rig.got(),
        vec![
            refused(ErrorCode::UnknownOperation, 9),
            refused(ErrorCode::UnknownOperation, 9),
            refused(ErrorCode::UnknownOperation, 1),
            begun(2, false),
            refused(ErrorCode::UnknownOperation, 2),
            refused(ErrorCode::UnknownOperation, 2),
        ]
    );
    assert_eq!(rig.engines.release_results(), 1);
    assert_eq!(
        rig.got(),
        vec![piece_done(2, 0), Server::StreamEnded { id: 2 }]
    );
}

// The log is kept by `log_capture`, which the tests of the runners share: a
// process has one logger.
#[test]
fn no_line_of_the_log_holds_what_was_said() {
    crate::log_capture::capture_the_log();
    const SPOKEN: &str = "Zitronenfalter";
    const WRITTEN: &str = "Quittengelee";
    // A word of its own in each thing a post-processing carries.
    const IN_TEXT: &str = "Stachelbeere";
    const IN_INSTRUCTION: &str = "Holunderblüte";
    const IN_PROMPT_NAME: &str = "Mirabelle";
    const IN_PROMPT: &str = "Sanddorn";
    const IN_TERM: &str = "Hagebutte";
    const IN_HEARD: &str = "Schlehdorn";
    const IN_EARLIER: &str = "Preiselbeere";
    const IN_REPLACED: &str = "Brombeergeist";
    const IN_SELECTION: &str = "Johannisbeere";
    const IN_FALLBACK: &str = "Apfelbeere";
    const IN_PIECE: &str = "Aroniabeere";
    // The computer's id (`llm_request`): never in the log either.
    const IN_ID: &str = "qu1tt3";
    const IN_KEY: &str = "sk-Vogelbeere";
    const IN_PROVIDERS_MODEL: &str = "Moltebeere";
    const IN_UNKNOWN_MODEL: &str = "Heidelbeere";
    const IN_UNKNOWN_PROVIDER: &str = "Maulbeere";
    const IN_REQUIRES: &str = "Kornelkirsche";
    const IN_RESULT: &str = "Felsenbirne";
    const IN_REQUEST: &str = "Mispel";
    let in_a_job = [
        IN_TEXT,
        IN_INSTRUCTION,
        IN_PROMPT_NAME,
        IN_PROMPT,
        IN_TERM,
        IN_HEARD,
        IN_EARLIER,
        IN_REPLACED,
        IN_SELECTION,
        IN_FALLBACK,
        IN_PIECE,
        IN_ID,
    ];
    let beside_a_job = [
        IN_KEY,
        IN_PROVIDERS_MODEL,
        IN_UNKNOWN_MODEL,
        IN_UNKNOWN_PROVIDER,
        IN_REQUIRES,
        IN_RESULT,
        IN_REQUEST,
    ];
    let fake = TestPostProcessing::new();
    let mut rig = Rig::build(
        TestEngines::with_places(1),
        fake.clone(),
        limits(),
        0,
        "logtest",
    );
    rig.engines.runs.answer_run(Ok(RunText {
        text: format!("Das {WRITTEN} steht im Keller."),
        language: Some("de".to_string()),
    }));
    rig.engines.runs.answer_run(Ok(RunText {
        text: format!("Noch ein Glas {WRITTEN}."),
        language: None,
    }));

    rig.say(begin(1, true, true));
    rig.audio(AudioKind::Stream, 1, 2 * SECOND);
    rig.engines.places[0].report(StreamUpdate::Partial(format!(" Der {SPOKEN} fliegt")));
    rig.engines.places[0].report(StreamUpdate::Final(format!(" Der {SPOKEN}")));
    rig.say(cut(1, 0, SECOND));
    rig.say(end(1));
    rig.say(run(2));
    rig.audio(AudioKind::Run, 2, SECOND);
    rig.say(App::Cancel { id: 3 });
    // A message nobody knows may hold anything.
    let now = rig.now;
    rig.session
        .on_text(&format!(r#"{{"type":"dictate","text":"{SPOKEN}"}}"#), now);

    // A post-processing with a word of its own in everything it carries.
    let marked = Job {
        text: format!("die {IN_TEXT} ist reif"),
        instruction: Some(format!("schreib es der {IN_INSTRUCTION}")),
        prompts: vec![JobPrompt {
            name: IN_PROMPT_NAME.to_string(),
            text: format!("Write like {IN_PROMPT}."),
        }],
        known_terms: vec![IN_TERM.to_string()],
        misheard: vec![JobMisheard {
            heard: IN_HEARD.to_string(),
            term: IN_TERM.to_string(),
        }],
        context: Some(JobContext {
            parts: Vec::new(),
            earlier: vec![format!("Gestern gab es {IN_EARLIER}.")],
            word_replacements: vec![WordReplacement {
                original: IN_REPLACED.to_string(),
                replacement: IN_TERM.to_string(),
            }],
            selection: Some(JobSelection {
                text: format!("der Satz mit {IN_SELECTION}"),
                used: SelectionUse::Context,
                app: None,
            }),
            pieces: vec![danywhere_core::collected_context::ContextPiece {
                text: format!("ein Glas {IN_PIECE}"),
                app: Some("Notes".to_string()),
            }],
        }),
        effort: Some("low".to_string()),
        // The way a job says for OpenRouter is no content of a dictation,
        // and stays out of the log all the same.
        openrouter_way: Some(danywhere_core::openrouter_way::OpenRouterWay::Free {
            models: vec![format!("frei/{IN_FALLBACK}:free")],
        }),
        time_limit_ms: 60_000,
        name_check: None,
        request_id: Some(IN_ID.to_string()),
    };
    let with = |id: OpId, model: JobModel, requires: &[&str]| App::PostProcess {
        id,
        model,
        requires: requires.iter().map(|name| name.to_string()).collect(),
        job: marked.clone(),
    };
    // One handed on with its key: it waits, and is done.
    let keyed = JobModel::Forwarded {
        provider: PROVIDER.to_string(),
        model: IN_PROVIDERS_MODEL.to_string(),
        api_key: Secret::new(IN_KEY),
    };
    let handed_on = with(4, keyed.clone(), &[]);
    let bytes = handed_on.to_json().len();
    rig.say(handed_on);
    fake.tell(0, JobEvent::Queued(1));
    fake.tell(
        0,
        JobEvent::Done(JobDone {
            text: format!("Die {IN_RESULT} ist reif."),
            request: JobRequest {
                system: Some(format!("Write like {IN_PROMPT}.")),
                user: format!("<transcript>die {IN_REQUEST}</transcript>"),
            },
            prompt: format!("Write like {IN_PROMPT}."),
            effort_refused: false,
            waited_ms: 1200,
            ms: 3400,
        }),
    );
    // One for a model of the server's own, which fails.
    rig.say(with(5, own_model(), &[]));
    fake.tell(
        1,
        failed(
            ErrorCode::PostProcessFailed,
            Some(JobFailure::Status),
            Some(503),
        ),
    );
    // A warm-up.
    rig.say(App::PostProcessWarm {
        id: 6,
        model: own_model(),
        requires: Vec::new(),
        job: Job {
            text: String::new(),
            ..marked.clone()
        },
    });
    fake.tell(2, JobEvent::Warmed { ms: 340 });
    // Four that are refused: a model and a provider only the app names,
    // something a later build would know, and a queue that is full.
    let unknown = JobModel::Own {
        id: IN_UNKNOWN_MODEL.to_string(),
    };
    let elsewhere = JobModel::Forwarded {
        provider: IN_UNKNOWN_PROVIDER.to_string(),
        model: IN_PROVIDERS_MODEL.to_string(),
        api_key: Secret::new(IN_KEY),
    };
    rig.say(with(7, unknown, &[]));
    rig.say(with(7, elsewhere, &[]));
    rig.say(with(7, own_model(), &[IN_REQUIRES]));
    fake.refuse_next(ErrorCode::QueueFull);
    rig.say(with(7, own_model(), &[]));
    // And one that is cancelled.
    rig.say(with(8, own_model(), &[]));
    rig.say(App::Cancel { id: 8 });
    rig.session.close();

    // The session did carry the words …
    let sent = format!("{:?}", rig.got());
    assert!(sent.contains(SPOKEN) && sent.contains(WRITTEN), "{sent}");
    assert!(
        sent.contains(IN_RESULT) && sent.contains(IN_REQUEST) && sent.contains(IN_PROMPT),
        "{sent}"
    );
    // … and those of a post-processing to the queue, with its key …
    let handed = fake.handed();
    assert_eq!(handed.len(), 4);
    assert_eq!(handed[0].model, keyed);
    // As JSON, since a piece's `Debug` output leaves its text out.
    let job_handed = serde_json::to_string(&handed[0].job).unwrap();
    for word in in_a_job {
        assert!(job_handed.contains(word), "{word} is not in {job_handed}");
    }
    // … and wrote about itself …
    let lines = crate::log_capture::lines();
    let own = lines.iter().filter(|line| line.contains("logtest")).count();
    assert!(own >= 5, "only {own} lines of this session: {lines:?}");
    // … with a line for each post-processing that says who asked, of which
    // model, how much, how long it waited and ran, and how it ended …
    let about = |what: &str| -> Vec<&String> {
        let lines = lines.iter();
        lines
            .filter(|line| line.starts_with("logtest: ") && line.contains(what))
            .collect()
    };
    let says = |what: &str, parts: &[&str]| {
        let found = about(what);
        assert_eq!(found.len(), 1, "lines of {what}: {found:?}");
        for part in parts {
            assert!(found[0].contains(part), "{part} is not in: {}", found[0]);
        }
    };
    let size = format!("{bytes} bytes");
    says(
        "post-processing 4:",
        &[
            "handed on to anthropic",
            size.as_str(),
            "waited 1200 ms",
            "ran 3400 ms",
            "(done)",
        ],
    );
    says(
        "post-processing 5:",
        &[
            "own model gemma-4-12b",
            "waited 0 ms",
            "ran 12 ms",
            "(PostProcessFailed: Status 503)",
        ],
    );
    says(
        "warm-up 6:",
        &["own model gemma-4-12b", "ran 340 ms", "(warmed)"],
    );
    let refusals = about("post-processing 7:");
    let codes = [
        "UnknownModel",
        "NotForwarded",
        "UnmetRequirement",
        "QueueFull",
    ];
    assert_eq!(refusals.len(), codes.len(), "{refusals:?}");
    for (line, code) in refusals.iter().zip(codes) {
        assert!(
            line.contains(&format!("(refused: {code})")),
            "{code} is not in: {line}"
        );
    }
    // … but no line holds any of them.
    for line in &lines {
        assert!(
            !line.contains(SPOKEN) && !line.contains(WRITTEN),
            "a line of the log holds what was said: {line}"
        );
        for word in in_a_job.iter().chain(&beside_a_job) {
            assert!(
                !line.contains(word),
                "a line of the log holds {word}, which a post-processing carried: {line}"
            );
        }
    }
}

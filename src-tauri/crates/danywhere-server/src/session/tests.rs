//! Tests of `session`, moved out of `session.rs` when it had grown past
//! 2000 lines (rule 7 of AGENTS.md).

use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once, PoisonError};
use std::time::Duration;

use danywhere_core::post_process_job::{Job, JobModel};
use danywhere_core::recognition::testing::RecordingRuns;
use danywhere_core::recognition::{RunEngine, RunError, RunRequest, RunText};
use danywhere_core::server_protocol::{
    audio_message, AudioHead, AudioKind, ClientMessage as App, ErrorCode, OfferedModel, OpId,
    PostProcessOffer, Refusal, ServerMessage as Server, UpdateKind, PROTOCOL,
};
use danywhere_core::settings::Secret;
use danywhere_core::speech_engine::testing::RecordingEngine;
use danywhere_core::speech_engine::{
    SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use crate::engines::{LiveRefused, RunDone, RunOutcome, RunRefused};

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
    fn on(engines: Arc<TestEngines>, limits: Limits, label: &str) -> Self {
        let (sender, received) = unbounded_channel();
        let now = Instant::now();
        let config = SessionConfig {
            server: "testserver".to_string(),
            version: "0.0.0".to_string(),
            limits,
            max_operations: 4,
            label: label.to_string(),
        };
        let session = Session::new(engines.clone(), config, Outbox::new(sender), now);
        Self {
            session,
            engines,
            received,
            now,
        }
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

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps every line of the log, of every test of this crate.
struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        LINES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record.args().to_string());
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

fn capture_the_log() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&CAPTURE).expect("no other logger in this crate's tests");
        log::set_max_level(log::LevelFilter::Trace);
    });
}

#[test]
fn no_line_of_the_log_holds_what_was_said() {
    capture_the_log();
    const SPOKEN: &str = "Zitronenfalter";
    const WRITTEN: &str = "Quittengelee";
    let mut rig = Rig::on(TestEngines::with_places(1), limits(), "logtest");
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
    rig.session.close();

    // The session did carry the words …
    let sent = format!("{:?}", rig.got());
    assert!(sent.contains(SPOKEN) && sent.contains(WRITTEN), "{sent}");
    // … and wrote about itself …
    let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let own = lines.iter().filter(|line| line.contains("logtest")).count();
    assert!(own >= 5, "only {own} lines of this session: {lines:?}");
    // … but no line holds them.
    for line in &lines {
        assert!(
            !line.contains(SPOKEN) && !line.contains(WRITTEN),
            "a line of the log holds what was said: {line}"
        );
    }
}

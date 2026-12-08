//! DanyWhere Server: the engines the server holds, their places and their
//! queues ([`Engines`] for every session).
//!
//! An engine holds one model for one purpose, in a process of its own
//! (`danywhere_core::speech_engine`, `danywhere_core::recognition`). So the
//! server keeps:
//!
//! - **a place per live stream:** an engine of the preview's model each. A
//!   stream takes a free place and gives it back when it is dropped; with
//!   every place taken a stream is refused, since a live stream can't wait.
//! - **a queue per model that writes text:** one engine, and a thread that
//!   runs the pieces and recordings one after the other, in the order they
//!   came. Two models run side by side.
//!
//! Nothing here stops an engine for a cancel: an engine's cancel ends its
//! process, and the process is shared with every other session. Whoever no
//! longer wants a text drops it.

use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use danywhere_core::recognition::{LoadRequest, RunEngine, RunError, RunRequest};
use danywhere_core::server_protocol::{OfferedModel, SAMPLE_RATE};
use danywhere_core::speech_engine::{SpeechEngine, SpeechStream, StreamRequest, StreamSink};
use log::{info, warn};

use crate::engines::{Engines, LiveRefused, RunDone, RunOutcome, RunRefused};

/// A model that shows words while a recording runs.
pub struct LiveModel {
    /// Its id in the catalog, as the offer names it.
    pub id: String,
    /// Its file.
    pub model: PathBuf,
    /// One engine per place: as many live streams run at once.
    pub places: Vec<Arc<dyn SpeechEngine>>,
}

/// A model that writes the text of pieces and whole recordings.
pub struct TextModel {
    /// Its id in the catalog, as the offer names it.
    pub id: String,
    /// Its file.
    pub model: PathBuf,
    pub engine: Arc<dyn RunEngine>,
    /// The engine's name in an answer (`sharplight`).
    pub engine_name: &'static str,
    /// How long a run of so many samples may take.
    pub run_limit: fn(usize) -> Duration,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The places of a model for live streams, and which of them are taken.
struct LivePlaces {
    id: String,
    model: PathBuf,
    places: Vec<Arc<dyn SpeechEngine>>,
    taken: Arc<Mutex<Vec<bool>>>,
}

/// A piece or a recording that waits for its turn.
struct Job {
    pcm: Vec<f32>,
    request: RunRequest,
    done: RunDone,
}

/// A model that writes text, and the queue of what waits for it.
struct TextQueue {
    id: String,
    model: PathBuf,
    engine: Arc<dyn RunEngine>,
    /// What the engine said of a run's wishes when it loaded the model;
    /// nothing before that.
    takes: Mutex<Takes>,
    /// What the model's thread takes its jobs from; the thread ends when the
    /// pool is dropped.
    jobs: mpsc::Sender<Job>,
}

/// What a model's engine does with a run's wishes, as it said when it
/// loaded the model. An engine from before the wishes says nothing, which
/// is neither.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Takes {
    /// It passes a run's word lists and its wish for a second try on to the
    /// model.
    vocabulary: bool,
    /// The model translates into English, and the engine passes a run's
    /// wish for it on.
    translate: bool,
}

impl TextQueue {
    /// `request` with the wishes the model's engine takes and no other: an
    /// engine is asked only for what it said it does
    /// (`danywhere_core::recognition::RunRequest`). The offer says the same
    /// to the app, which asks for nothing else; whatever a client asks
    /// beyond it is left out here, and the run goes on without it. A line
    /// of the log names each wish that was left out, a word list by the
    /// number of its terms and nothing more.
    fn asked(&self, mut request: RunRequest) -> RunRequest {
        let takes = *lock(&self.takes);
        let mut left_out: Vec<String> = Vec::new();
        if !takes.vocabulary {
            if !request.vocabulary.is_empty() {
                left_out.push(format!(
                    "its word list of {} terms",
                    request.vocabulary.len()
                ));
                request.vocabulary.clear();
            }
            if request.retry_failed {
                left_out.push("its wish for a second try".to_string());
                request.retry_failed = false;
            }
        }
        if !takes.translate && request.translate {
            left_out.push("its wish to translate".to_string());
            request.translate = false;
        }
        if !left_out.is_empty() {
            info!(
                "Model {}: a run goes on without {}, which the model's engine doesn't take",
                self.id,
                left_out.join(", ")
            );
        }
        request
    }
}

/// What a model's thread runs its jobs with.
struct Worker {
    id: String,
    engine: Arc<dyn RunEngine>,
    engine_name: &'static str,
    run_limit: fn(usize) -> Duration,
}

impl Worker {
    /// Runs the jobs one after the other, in the order they came, until the
    /// pool is gone.
    fn work(self, waiting: mpsc::Receiver<Job>) {
        for job in waiting {
            let began = Instant::now();
            let limit = (self.run_limit)(job.pcm.len());
            let result = self.engine.run(&job.pcm, &job.request, limit);
            let ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
            if result.is_err() {
                // Why, the engine says in its own lines.
                warn!(
                    "Model {}: a run of {:.1} s of audio failed after {ms} ms",
                    self.id,
                    job.pcm.len() as f64 / f64::from(SAMPLE_RATE)
                );
            }
            (job.done)(result.map(|text| RunOutcome {
                text,
                ms,
                engine: self.engine_name,
            }));
        }
    }
}

/// The engines the server holds.
pub struct Pool {
    live: Vec<LivePlaces>,
    text: Vec<TextQueue>,
}

impl Pool {
    /// The pool of these models. Nothing is loaded yet ([`Pool::load`]);
    /// each model that writes text has its queue's thread from now on.
    pub fn new(live: Vec<LiveModel>, text: Vec<TextModel>) -> Self {
        let live = live
            .into_iter()
            .map(|model| LivePlaces {
                taken: Arc::new(Mutex::new(vec![false; model.places.len()])),
                id: model.id,
                model: model.model,
                places: model.places,
            })
            .collect();
        let text = text
            .into_iter()
            .map(|model| {
                let (jobs, waiting) = mpsc::channel::<Job>();
                let worker = Worker {
                    id: model.id.clone(),
                    engine: Arc::clone(&model.engine),
                    engine_name: model.engine_name,
                    run_limit: model.run_limit,
                };
                let spawned = thread::Builder::new()
                    .name(format!("text-{}", model.id))
                    .spawn(move || worker.work(waiting));
                if let Err(error) = spawned {
                    // Its runs are answered as failed ([`Engines::run`]).
                    warn!("Model {}: its queue has no thread ({error})", model.id);
                }
                TextQueue {
                    id: model.id,
                    model: model.model,
                    engine: model.engine,
                    takes: Mutex::default(),
                    jobs,
                }
            })
            .collect();
        Self { live, text }
    }

    /// Loads every model. A model that writes text is waited for, `limit`
    /// at most; a place for live streams is told to load and does so on its
    /// own, a stream begun meanwhile waiting in its engine. `Err` names the
    /// model that didn't load: the server then has no offer to stand by.
    pub fn load(&self, limit: Duration) -> Result<(), String> {
        for queue in &self.text {
            let request = LoadRequest {
                model: queue.model.clone(),
                cpu_only: false,
            };
            let loaded = queue
                .engine
                .load(&request, limit)
                .map_err(|reason| format!("the model {} wasn't loaded: {reason}", queue.id))?;
            *lock(&queue.takes) = Takes {
                vocabulary: loaded.takes_vocabulary,
                translate: loaded.translates,
            };
            info!(
                "Model {}: loaded on {} ({}), for pieces and whole recordings (word lists: {}, \
                 translating: {})",
                queue.id,
                loaded.provider,
                loaded.device,
                if loaded.takes_vocabulary { "yes" } else { "no" },
                if loaded.translates { "yes" } else { "no" }
            );
        }
        for live in &self.live {
            for (index, place) in live.places.iter().enumerate() {
                if !place.load(&live.model) {
                    return Err(format!(
                        "place {} of the model {} couldn't be started",
                        index + 1,
                        live.id
                    ));
                }
            }
            info!(
                "Model {}: {} places for live streams",
                live.id,
                live.places.len()
            );
        }
        Ok(())
    }
}

impl Engines for Pool {
    fn offer(&self) -> Vec<OfferedModel> {
        let mut offer: Vec<OfferedModel> = self
            .live
            .iter()
            .map(|live| OfferedModel {
                id: live.id.clone(),
                live: true,
                whole: false,
                ..OfferedModel::default()
            })
            .collect();
        for queue in &self.text {
            // What its engine said when it loaded the model: the app asks a
            // run for nothing else.
            let takes = *lock(&queue.takes);
            match offer.iter_mut().find(|offered| offered.id == queue.id) {
                Some(offered) => {
                    offered.whole = true;
                    offered.vocabulary = takes.vocabulary;
                    offered.translate = takes.translate;
                }
                None => offer.push(OfferedModel {
                    id: queue.id.clone(),
                    live: false,
                    whole: true,
                    vocabulary: takes.vocabulary,
                    translate: takes.translate,
                }),
            }
        }
        offer
    }

    fn begin_live(
        &self,
        model: &str,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Result<Box<dyn SpeechStream>, LiveRefused> {
        let Some(live) = self.live.iter().find(|live| live.id == model) else {
            return Err(if self.text.iter().any(|queue| queue.id == model) {
                LiveRefused::NotLive
            } else {
                LiveRefused::UnknownModel
            });
        };
        let mut taken = lock(&live.taken);
        let mut free = false;
        for (index, place) in live.places.iter().enumerate() {
            if taken[index] {
                continue;
            }
            free = true;
            // Nothing for an engine that holds the model; one whose process
            // ended is started again. One that doesn't start is passed over.
            if !place.load(&live.model) {
                continue;
            }
            let Some(stream) = place.begin_stream(request, updates) else {
                return Err(LiveRefused::Unavailable);
            };
            taken[index] = true;
            return Ok(Box::new(Leased {
                stream: Some(stream),
                taken: Arc::clone(&live.taken),
                index,
            }));
        }
        Err(if free {
            LiveRefused::Unavailable
        } else {
            LiveRefused::Busy
        })
    }

    fn run(
        &self,
        model: &str,
        pcm: Vec<f32>,
        request: RunRequest,
        done: RunDone,
    ) -> Result<(), RunRefused> {
        let Some(queue) = self.text.iter().find(|queue| queue.id == model) else {
            return Err(if self.live.iter().any(|live| live.id == model) {
                RunRefused::NotWhole
            } else {
                RunRefused::UnknownModel
            });
        };
        let request = queue.asked(request);
        if let Err(mpsc::SendError(job)) = queue.jobs.send(Job { pcm, request, done }) {
            // The queue's thread is gone: answered here, so that nobody
            // waits for a text that never comes.
            warn!("Model {}: its queue takes nothing", queue.id);
            (job.done)(Err(RunError::Failed(
                "the model's queue is gone".to_string(),
            )));
        }
        Ok(())
    }
}

/// A live stream in a place of the pool. Dropping it ends the stream in its
/// engine and frees the place.
struct Leased {
    /// `None` only while it is dropped.
    stream: Option<Box<dyn SpeechStream>>,
    taken: Arc<Mutex<Vec<bool>>>,
    index: usize,
}

impl SpeechStream for Leased {
    fn feed(&mut self, pcm: &[f32]) {
        if let Some(stream) = self.stream.as_mut() {
            stream.feed(pcm);
        }
    }
}

impl Drop for Leased {
    fn drop(&mut self) {
        // The stream ends before its place is free for the next one.
        self.stream = None;
        if let Some(taken) = lock(&self.taken).get_mut(self.index) {
            *taken = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Mutex};
    use std::time::Instant;

    use danywhere_core::recognition::testing::RecordingRuns;
    use danywhere_core::recognition::{LoadRequest, Loaded, RunError, RunText};
    use danywhere_core::server_protocol::{
        audio_message, AudioHead, AudioKind, ClientMessage, Limits, RunWishes, ServerMessage,
    };
    use danywhere_core::speech_engine::testing::RecordingEngine;
    use danywhere_core::speech_engine::StreamUpdate;

    use crate::engines::RunOutcome;
    use crate::session::tests::{capture_the_log, LINES};
    use crate::session::{Outbox, Session, SessionConfig};

    const LIVE: &str = "nemotron-3.5-asr-streaming-0.6b";
    const LIVE_FILE: &str = "/models/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
    const TEXT: &str = "parakeet-ultra";
    const TEXT_FILE: &str = "/models/parakeet-ultra-Q8_0.gguf";
    const OTHER: &str = "canary-1b-v2";
    /// How long a test waits for another thread before it gives up.
    const WAIT: Duration = Duration::from_secs(5);

    fn live_model(places: &[RecordingEngine]) -> LiveModel {
        LiveModel {
            id: LIVE.to_string(),
            model: PathBuf::from(LIVE_FILE),
            places: places
                .iter()
                .map(|place| Arc::new(place.clone()) as Arc<dyn SpeechEngine>)
                .collect(),
        }
    }

    fn text_model(id: &str, engine: Arc<dyn RunEngine>) -> TextModel {
        TextModel {
            id: id.to_string(),
            model: PathBuf::from(format!("/models/{id}-Q8_0.gguf")),
            engine,
            engine_name: "sharplight",
            run_limit: |_| Duration::from_secs(30),
        }
    }

    fn no_words() -> StreamSink {
        Box::new(|_| {})
    }

    /// A run engine whose runs wait until the test opens the gate, one
    /// opening per run: a run under way.
    struct Gated {
        inner: RecordingRuns,
        /// The samples of each run as it begins.
        began: mpsc::Sender<usize>,
        gate: Mutex<mpsc::Receiver<()>>,
        running: AtomicUsize,
        most_at_once: AtomicUsize,
    }

    /// A gated engine, what tells that a run began, and what opens the gate.
    fn gated() -> (Arc<Gated>, mpsc::Receiver<usize>, mpsc::Sender<()>) {
        let (began, begun) = mpsc::channel();
        let (open, gate) = mpsc::channel();
        let engine = Arc::new(Gated {
            inner: RecordingRuns::default(),
            began,
            gate: Mutex::new(gate),
            running: AtomicUsize::new(0),
            most_at_once: AtomicUsize::new(0),
        });
        (engine, begun, open)
    }

    impl RunEngine for Gated {
        fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
            self.inner.load(request, limit)
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
            let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.most_at_once.fetch_max(running, Ordering::SeqCst);
            let _ = self.began.send(pcm.len());
            let _ = self.gate.lock().unwrap().recv_timeout(WAIT);
            let result = self.inner.run(pcm, request, limit);
            self.running.fetch_sub(1, Ordering::SeqCst);
            result
        }

        fn cancel(&self) {
            self.inner.cancel();
        }

        fn unload(&self) {
            self.inner.unload();
        }

        fn failing(&self) -> bool {
            self.inner.failing()
        }
    }

    /// Where the results of a test's runs arrive, each with the tag its run
    /// was given.
    struct Results {
        sender: mpsc::Sender<(usize, Result<RunOutcome, RunError>)>,
        receiver: mpsc::Receiver<(usize, Result<RunOutcome, RunError>)>,
    }

    impl Results {
        fn new() -> Self {
            let (sender, receiver) = mpsc::channel();
            Self { sender, receiver }
        }

        fn done(&self, tag: usize) -> RunDone {
            let sender = self.sender.clone();
            Box::new(move |result| {
                let _ = sender.send((tag, result));
            })
        }

        /// The next result, waited for.
        fn next(&self) -> Option<(usize, Result<RunOutcome, RunError>)> {
            self.receiver.recv_timeout(WAIT).ok()
        }

        fn next_tag(&self) -> Option<usize> {
            self.next().map(|(tag, _)| tag)
        }
    }

    #[test]
    fn the_offer_names_each_model_with_what_it_does() {
        let pool = Pool::new(
            vec![live_model(&[RecordingEngine::default()])],
            vec![
                text_model(TEXT, Arc::new(RecordingRuns::default())),
                text_model(OTHER, Arc::new(RecordingRuns::default())),
            ],
        );
        assert_eq!(
            pool.offer(),
            vec![
                OfferedModel {
                    id: LIVE.to_string(),
                    live: true,
                    whole: false,
                    ..OfferedModel::default()
                },
                OfferedModel {
                    id: TEXT.to_string(),
                    live: false,
                    whole: true,
                    ..OfferedModel::default()
                },
                OfferedModel {
                    id: OTHER.to_string(),
                    live: false,
                    whole: true,
                    ..OfferedModel::default()
                },
            ]
        );
    }

    #[test]
    fn a_model_held_both_ways_is_offered_once_for_both() {
        let live = LiveModel {
            id: TEXT.to_string(),
            model: PathBuf::from(TEXT_FILE),
            places: vec![Arc::new(RecordingEngine::default())],
        };
        let pool = Pool::new(
            vec![live],
            vec![text_model(TEXT, Arc::new(RecordingRuns::default()))],
        );
        assert_eq!(
            pool.offer(),
            vec![OfferedModel {
                id: TEXT.to_string(),
                live: true,
                whole: true,
                ..OfferedModel::default()
            }]
        );
    }

    #[test]
    fn loading_loads_every_place_and_every_model_that_writes_text() {
        let places = [RecordingEngine::default(), RecordingEngine::default()];
        let runs = RecordingRuns::default();
        let pool = Pool::new(
            vec![live_model(&places)],
            vec![text_model(TEXT, Arc::new(runs.clone()))],
        );
        assert!(places.iter().all(|place| place.loads().is_empty()));
        assert_eq!(pool.load(WAIT), Ok(()));
        for place in &places {
            assert_eq!(place.loads(), vec![PathBuf::from(LIVE_FILE)]);
        }
        assert_eq!(
            runs.loads(),
            vec![LoadRequest {
                model: PathBuf::from(TEXT_FILE),
                cpu_only: false
            }]
        );
    }

    #[test]
    fn a_model_that_does_not_load_is_named_and_the_pool_is_not_ready() {
        let runs = RecordingRuns::default();
        runs.answer_load(Err("no such file".to_string()));
        let pool = Pool::new(Vec::new(), vec![text_model(TEXT, Arc::new(runs))]);
        let failed = pool.load(WAIT).expect_err("the model didn't load");
        assert!(failed.contains(TEXT), "{failed}");
        assert!(failed.contains("no such file"), "{failed}");

        let place = RecordingEngine::default();
        place.refuse_to_start();
        let pool = Pool::new(vec![live_model(&[place])], Vec::new());
        let failed = pool.load(WAIT).expect_err("the place didn't start");
        assert!(failed.contains(LIVE), "{failed}");
    }

    #[test]
    fn a_live_stream_takes_a_place_and_gives_it_back_when_it_is_dropped() {
        let places = [RecordingEngine::default(), RecordingEngine::default()];
        let pool = Pool::new(vec![live_model(&places)], Vec::new());
        let german = StreamRequest {
            language: Some("de".to_string()),
        };

        let mut first = pool
            .begin_live(LIVE, &german, no_words())
            .expect("the first place");
        let second = pool
            .begin_live(LIVE, &StreamRequest::default(), no_words())
            .expect("the second place");
        assert_eq!(
            pool.begin_live(LIVE, &german, no_words()).err(),
            Some(LiveRefused::Busy)
        );
        // Each stream has an engine of its own, loaded with the model.
        assert_eq!(places[0].requests(), vec![german.clone()]);
        assert_eq!(places[1].requests(), vec![StreamRequest::default()]);
        assert_eq!(places[0].loads(), vec![PathBuf::from(LIVE_FILE)]);
        first.feed(&[0.0; 512]);
        assert_eq!(places[0].samples(), 512);
        assert_eq!(places[1].samples(), 0);

        drop(first);
        assert_eq!(places[0].ended(), 1);
        let again = pool
            .begin_live(LIVE, &german, no_words())
            .expect("the place that was given back");
        assert_eq!(places[0].requests().len(), 2);
        assert_eq!(
            pool.begin_live(LIVE, &german, no_words()).err(),
            Some(LiveRefused::Busy)
        );
        drop(second);
        drop(again);
        assert_eq!(places[1].ended(), 1);
    }

    #[test]
    fn a_streams_words_reach_whoever_began_it() {
        let place = RecordingEngine::default();
        let pool = Pool::new(vec![live_model(std::slice::from_ref(&place))], Vec::new());
        let (words, heard) = mpsc::channel();
        let stream = pool
            .begin_live(
                LIVE,
                &StreamRequest::default(),
                Box::new(move |update| {
                    let _ = words.send(update);
                }),
            )
            .expect("a place");
        assert!(place.report(StreamUpdate::Final(" Heute".to_string())));
        assert_eq!(
            heard.try_recv().ok(),
            Some(StreamUpdate::Final(" Heute".to_string()))
        );
        drop(stream);
        assert!(!place.report(StreamUpdate::Partial(" zu spät".to_string())));
    }

    #[test]
    fn a_model_is_refused_for_what_the_pool_does_not_hold_it_for() {
        let pool = Pool::new(
            vec![live_model(&[RecordingEngine::default()])],
            vec![text_model(TEXT, Arc::new(RecordingRuns::default()))],
        );
        let results = Results::new();
        assert_eq!(
            pool.begin_live(TEXT, &StreamRequest::default(), no_words())
                .err(),
            Some(LiveRefused::NotLive)
        );
        assert_eq!(
            pool.begin_live("whisper-small", &StreamRequest::default(), no_words())
                .err(),
            Some(LiveRefused::UnknownModel)
        );
        assert_eq!(
            pool.run(LIVE, vec![0.0; 16], RunRequest::default(), results.done(1)),
            Err(RunRefused::NotWhole)
        );
        assert_eq!(
            pool.run(
                "whisper-small",
                vec![0.0; 16],
                RunRequest::default(),
                results.done(2)
            ),
            Err(RunRefused::UnknownModel)
        );
        // What was refused is never answered.
        assert!(results
            .receiver
            .recv_timeout(Duration::from_millis(50))
            .is_err());
    }

    #[test]
    fn a_place_whose_engine_does_not_start_is_passed_over() {
        let places = [RecordingEngine::default(), RecordingEngine::default()];
        let pool = Pool::new(vec![live_model(&places)], Vec::new());
        places[0].refuse_to_start();
        let stream = pool
            .begin_live(LIVE, &StreamRequest::default(), no_words())
            .expect("the place that starts");
        assert_eq!(places[1].requests().len(), 1);
        // The only place left can't run: that is not "every place taken".
        assert_eq!(
            pool.begin_live(LIVE, &StreamRequest::default(), no_words())
                .err(),
            Some(LiveRefused::Unavailable)
        );
        drop(stream);
    }

    #[test]
    fn a_run_is_answered_with_its_text_what_it_took_and_its_engine() {
        let runs = RecordingRuns::default();
        runs.answer_run(Ok(RunText {
            text: "Guten Morgen.".to_string(),
            language: Some("de".to_string()),
        }));
        runs.answer_run(Err(RunError::Failed(
            "the helper process ended".to_string(),
        )));
        let pool = Pool::new(Vec::new(), vec![text_model(TEXT, Arc::new(runs.clone()))]);
        let results = Results::new();
        let german = RunRequest {
            language: Some("de".to_string()),
            ..Default::default()
        };
        assert_eq!(
            pool.run(TEXT, vec![0.0; 320], german.clone(), results.done(1)),
            Ok(())
        );
        assert_eq!(
            pool.run(TEXT, vec![0.0; 160], RunRequest::default(), results.done(2)),
            Ok(())
        );
        let (tag, first) = results.next().expect("the first answer");
        let first = first.expect("a text");
        assert_eq!(tag, 1);
        assert_eq!(first.text.text, "Guten Morgen.");
        assert_eq!(first.text.language.as_deref(), Some("de"));
        assert_eq!(first.engine, "sharplight");
        assert!(first.ms < 5_000, "{} ms", first.ms);
        assert_eq!(
            results.next(),
            Some((
                2,
                Err(RunError::Failed("the helper process ended".to_string()))
            ))
        );
        assert_eq!(
            runs.runs(),
            vec![(320, german), (160, RunRequest::default())]
        );
    }

    #[test]
    fn the_pieces_of_one_model_run_one_after_the_other_in_the_order_they_came() {
        let (engine, begun, open) = gated();
        let pool = Pool::new(Vec::new(), vec![text_model(TEXT, engine.clone())]);
        let results = Results::new();
        let began = Instant::now();
        for samples in [100, 200, 300] {
            pool.run(
                TEXT,
                vec![0.0; samples],
                RunRequest::default(),
                results.done(samples),
            )
            .expect("taken");
        }
        // Handing three pieces over waited for none of them.
        assert!(began.elapsed() < Duration::from_secs(1));
        for samples in [100, 200, 300] {
            assert_eq!(begun.recv_timeout(WAIT), Ok(samples));
            // The next one waits for this one's end.
            assert!(begun.recv_timeout(Duration::from_millis(50)).is_err());
            open.send(()).expect("the engine waits");
            assert_eq!(results.next_tag(), Some(samples));
        }
        assert_eq!(engine.most_at_once.load(Ordering::SeqCst), 1);
        assert_eq!(engine.inner.cancels(), 0);
    }

    #[test]
    fn two_models_run_side_by_side() {
        let (first, first_begun, first_open) = gated();
        let (second, second_begun, second_open) = gated();
        let pool = Pool::new(
            Vec::new(),
            vec![text_model(TEXT, first), text_model(OTHER, second)],
        );
        let results = Results::new();
        pool.run(TEXT, vec![0.0; 100], RunRequest::default(), results.done(1))
            .expect("taken");
        pool.run(
            OTHER,
            vec![0.0; 200],
            RunRequest::default(),
            results.done(2),
        )
        .expect("taken");
        // Both are under way, and neither has ended.
        assert_eq!(first_begun.recv_timeout(WAIT), Ok(100));
        assert_eq!(second_begun.recv_timeout(WAIT), Ok(200));
        // The second model answers while the first still runs.
        second_open.send(()).expect("the engine waits");
        assert_eq!(results.next_tag(), Some(2));
        first_open.send(()).expect("the engine waits");
        assert_eq!(results.next_tag(), Some(1));
    }

    #[test]
    fn a_piece_of_a_cancelled_stream_is_run_to_its_end_and_its_text_goes_nowhere() {
        let (engine, begun, open) = gated();
        let place = RecordingEngine::default();
        let pool = Arc::new(Pool::new(
            vec![live_model(std::slice::from_ref(&place))],
            vec![text_model(TEXT, engine.clone())],
        ));
        let (sender, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let now = Instant::now();
        let mut session = Session::new(
            pool.clone(),
            SessionConfig {
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                limits: Limits::default(),
                max_operations: 4,
                label: "pool".to_string(),
            },
            Outbox::new(sender),
            now,
        );
        let say = |session: &mut Session, message: ClientMessage| {
            session.on_text(&message.to_json(), now);
        };
        say(
            &mut session,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: Some(TEXT.to_string()),
                language: None,
                wishes: RunWishes::default(),
            },
        );
        let audio = audio_message(
            AudioHead {
                kind: AudioKind::Stream,
                id: 1,
            },
            &[0.25; 3_200],
        );
        session.on_binary(&audio, now);
        say(
            &mut session,
            ClientMessage::StreamCut {
                id: 1,
                piece: 0,
                end: 1_600,
            },
        );
        assert_eq!(
            begun.recv_timeout(WAIT),
            Ok(1_600),
            "the piece is under way"
        );
        say(&mut session, ClientMessage::Cancel { id: 1 });
        assert_eq!(place.ended(), 1, "the preview's stream ended at once");

        // The engine finishes the piece; a run after it tells when its
        // answer has been dealt with.
        let results = Results::new();
        pool.run(TEXT, vec![0.0; 7], RunRequest::default(), results.done(7))
            .expect("taken");
        open.send(()).expect("the engine waits");
        assert_eq!(begun.recv_timeout(WAIT), Ok(7));
        open.send(()).expect("the engine waits");
        assert_eq!(results.next_tag(), Some(7));

        assert_eq!(engine.inner.runs().len(), 2, "the cancelled piece was run");
        assert_eq!(
            engine.inner.cancels(),
            0,
            "no engine is stopped for a cancel"
        );
        let mut said = Vec::new();
        while let Ok(message) = sent.try_recv() {
            said.push(message);
        }
        assert!(
            matches!(
                said.as_slice(),
                [
                    ServerMessage::Hello { .. },
                    ServerMessage::StreamBegun {
                        id: 1,
                        preview: true
                    }
                ]
            ),
            "{said:?}"
        );
    }

    const SMALL: &str = "whisper-small";
    const TURBO: &str = "whisper-large-v3-turbo";

    /// The terms of a word list.
    fn words() -> Vec<String> {
        vec!["Okonkwo".to_string(), "Brehmer".to_string()]
    }

    /// What an engine answers a load with when it passes a run's word lists
    /// on, and its wish to translate where the model does.
    fn passes_on(translates: bool) -> Loaded {
        Loaded {
            provider: "fake".to_string(),
            device: "a test".to_string(),
            takes_vocabulary: true,
            translates,
        }
    }

    /// Everything a run can ask for.
    fn everything() -> RunRequest {
        RunRequest {
            language: Some("de".to_string()),
            vocabulary: words(),
            translate: true,
            retry_failed: true,
        }
    }

    /// A pool of three models that write text, loaded: Whisper small, whose
    /// engine passes everything on; Whisper large-v3-turbo, which doesn't
    /// translate; and a model in an engine from before the wishes, which
    /// says nothing of them. With each model's engine.
    fn three_engines() -> (Pool, RecordingRuns, RecordingRuns, RecordingRuns) {
        let small = RecordingRuns::default();
        small.answer_load(Ok(passes_on(true)));
        let turbo = RecordingRuns::default();
        turbo.answer_load(Ok(passes_on(false)));
        let older = RecordingRuns::default();
        let pool = Pool::new(
            Vec::new(),
            vec![
                text_model(SMALL, Arc::new(small.clone())),
                text_model(TURBO, Arc::new(turbo.clone())),
                text_model(TEXT, Arc::new(older.clone())),
            ],
        );
        (pool, small, turbo, older)
    }

    #[test]
    fn the_offer_says_what_each_models_engine_said_when_it_loaded() {
        let (pool, ..) = three_engines();
        // Before a model is loaded nothing is promised of it.
        assert!(pool
            .offer()
            .iter()
            .all(|offered| !offered.vocabulary && !offered.translate));
        pool.load(WAIT).expect("every model loads");
        let said: Vec<(String, bool, bool)> = pool
            .offer()
            .into_iter()
            .map(|offered| (offered.id, offered.vocabulary, offered.translate))
            .collect();
        assert_eq!(
            said,
            vec![
                (SMALL.to_string(), true, true),
                (TURBO.to_string(), true, false),
                (TEXT.to_string(), false, false),
            ]
        );
    }

    #[test]
    fn a_run_reaches_an_engine_with_what_the_engine_takes_and_nothing_else() {
        let (pool, small, turbo, older) = three_engines();
        pool.load(WAIT).expect("every model loads");
        let results = Results::new();
        for (tag, model) in [SMALL, TURBO, TEXT].into_iter().enumerate() {
            assert_eq!(
                pool.run(model, vec![0.0; 320], everything(), results.done(tag)),
                Ok(())
            );
            assert_eq!(results.next_tag(), Some(tag));
        }
        // An engine that passes everything on gets everything.
        assert_eq!(small.runs(), vec![(320, everything())]);
        // One whose model doesn't translate isn't asked to.
        assert_eq!(
            turbo.runs(),
            vec![(
                320,
                RunRequest {
                    translate: false,
                    ..everything()
                }
            )]
        );
        // One that says nothing of word lists gets the run it always got.
        assert_eq!(
            older.runs(),
            vec![(
                320,
                RunRequest {
                    language: Some("de".to_string()),
                    ..RunRequest::default()
                }
            )]
        );
    }

    /// The lines of `lines` that say what a run for `model` goes on
    /// without.
    fn dropped_for(lines: &[String], model: &str) -> Vec<String> {
        lines
            .iter()
            .filter(|line| line.contains(model) && line.contains("goes on without"))
            .cloned()
            .collect()
    }

    #[test]
    fn what_a_run_goes_on_without_is_named_in_the_log_and_no_term_is() {
        capture_the_log();
        const TERM: &str = "Powidltascherl";
        let (pool, ..) = three_engines();
        pool.load(WAIT).expect("every model loads");
        let asked = RunRequest {
            vocabulary: vec![
                TERM.to_string(),
                "Okonkwo".to_string(),
                "Brehmer".to_string(),
            ],
            ..everything()
        };
        let results = Results::new();
        for (tag, model) in [SMALL, TURBO, TEXT].into_iter().enumerate() {
            assert_eq!(
                pool.run(model, vec![0.0; 320], asked.clone(), results.done(tag)),
                Ok(())
            );
            assert_eq!(results.next_tag(), Some(tag));
        }
        let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner).clone();
        // Nothing is dropped for an engine that takes everything.
        let small = dropped_for(&lines, SMALL);
        assert!(small.is_empty(), "{small:?}");
        // Whisper large-v3-turbo doesn't translate: that wish is named, and
        // no other.
        let turbo = dropped_for(&lines, TURBO);
        assert!(
            turbo
                .iter()
                .any(|line| line.contains("its wish to translate") && !line.contains("word list")),
            "{turbo:?}"
        );
        // An engine from before the wishes takes none of them; the word
        // list is named by the number of its terms.
        let older = dropped_for(&lines, TEXT);
        assert!(
            older.iter().any(|line| {
                line.contains("its word list of 3 terms")
                    && line.contains("its wish for a second try")
                    && line.contains("its wish to translate")
            }),
            "{older:?}"
        );
        for line in &lines {
            assert!(
                !line.contains(TERM),
                "a line of the log holds a term of a word list: {line}"
            );
        }
    }
}

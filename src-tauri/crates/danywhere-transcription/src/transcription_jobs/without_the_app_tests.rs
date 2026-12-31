use super::*;
use crate::transcription::testing::{manager, Fakes};
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::notice_board::testing::NoticeCall;
use danywhere_core::settings::RecordingStorageLimit;
use danywhere_core::surface::testing::SurfaceCall;
use danywhere_storage::history::HistoryManager;
use std::path::Path;
use std::time::Instant;
use TranscriptionJobStatus::{Finished, PostProcessing, Queued};

/// A post-processing that answers `answer` (`None`: it fails) and keeps
/// the texts it was given.
struct FakePostProcessing {
    answer: Option<String>,
    given: Mutex<Vec<String>>,
    /// The instructions it was given, in a spoken instruction's place.
    instructions: Mutex<Vec<Option<String>>>,
    /// What it says became of the context from earlier dictations.
    context_outcome: Option<EntryContextOutcome>,
    /// The collected context's pieces each query carried.
    pieces: Mutex<Vec<Vec<danywhere_core::collected_context::ContextPiece>>>,
    /// The parts of the text each query carried.
    text_parts: Mutex<Vec<Vec<danywhere_core::context_collection::TextPart>>>,
}

impl FakePostProcessing {
    fn answering(answer: Option<&str>) -> Arc<Self> {
        Self::saying(answer, None)
    }

    /// [`Self::answering`] that says `context_outcome` became of the
    /// context.
    fn saying(answer: Option<&str>, context_outcome: Option<EntryContextOutcome>) -> Arc<Self> {
        Arc::new(Self {
            answer: answer.map(str::to_string),
            given: Mutex::default(),
            instructions: Mutex::default(),
            context_outcome,
            pieces: Mutex::default(),
            text_parts: Mutex::default(),
        })
    }
}

/// The word list check isn't asked of these fakes: their entries have no
/// word list.
impl danywhere_core::word_list_check::CheckNames for FakePostProcessing {
    fn check_names<'a>(
        &'a self,
        _settings: &'a AppSettings,
        _asker: &'a danywhere_core::word_list_check::Asker,
        _text: &'a str,
        _candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> danywhere_core::word_list_check::CheckAnswer<'a> {
        Box::pin(async {
            Err(danywhere_core::word_list_check::CheckFailed::new(
                "no word list check in these tests",
                danywhere_core::failed_request::Reached::No,
            ))
        })
    }
}

impl danywhere_core::word_list_check::CheckNames for WaitingPostProcessing {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a danywhere_core::word_list_check::Asker,
        text: &'a str,
        candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> danywhere_core::word_list_check::CheckAnswer<'a> {
        danywhere_core::word_list_check::CheckNames::check_names(
            &*self.answers,
            settings,
            asker,
            text,
            candidates,
        )
    }

    fn server_offer(&self) -> Option<danywhere_core::post_process_place::ServerOffer> {
        danywhere_core::word_list_check::CheckNames::server_offer(&*self.answers)
    }
}

impl JobPostProcessing for FakePostProcessing {
    fn post_process(
        &self,
        _settings: &AppSettings,
        transcription: &str,
        _post_process: bool,
        context: &ContextQuery,
        _prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        self.given.lock().unwrap().push(transcription.to_string());
        // The pieces its block carries, the selection an entry from a build
        // before kept last (`collected_context::context_found_with_pieces`).
        let carried: Vec<danywhere_core::collected_context::ContextPiece> = context
            .pieces
            .iter()
            .chain(&context.kept_selection)
            .cloned()
            .collect();
        self.pieces.lock().unwrap().push(carried.clone());
        self.text_parts
            .lock()
            .unwrap()
            .push(context.text_parts.clone());
        self.instructions
            .lock()
            .unwrap()
            .push(spoken_instruction.map(str::to_string));
        ProcessedTranscription {
            final_text: self
                .answer
                .clone()
                .unwrap_or_else(|| transcription.to_string()),
            post_processed_text: self.answer.clone(),
            post_process_prompt: self.answer.as_ref().map(|_| "Fix it.".to_string()),
            post_process_prompt_name: self.answer.as_ref().map(|_| "Fix".to_string()),
            post_process_details: Default::default(),
            // A failure's request reached the provider, as a refused
            // key's does.
            post_process_sent: self.answer.is_none().then(sent_to_provider),
            post_process_failed_step: None,
            post_process_failure: self.answer.is_none().then(PostProcessFailure::unknown),
            let_go: false,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            context_outcome: self.context_outcome.clone(),
            // What its block carried went along where it gave a text.
            pieces_sent: if self.answer.is_some() {
                carried
            } else {
                Vec::new()
            },
        }
    }
}

/// The request of [`FakePostProcessing`]'s failure.
fn sent_to_provider() -> FailedRequest {
    FailedRequest {
        provider: Some(danywhere_core::failed_request::ProviderReached {
            id: "anthropic".to_string(),
            model: Some("claude-fable-5-2".to_string()),
            reached: danywhere_core::failed_request::Reached::Yes,
            through_server: false,
        }),
        ..FailedRequest::new(1_795_300_000)
    }
}

/// The failed requests entry `id` keeps.
fn failed_requests_of(history: &HistoryManager, id: i64) -> Vec<FailedRequest> {
    danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .expect("read")
        .and_then(|entry| entry.dictation)
        .map(|record| record.failed_requests)
        .unwrap_or_default()
}

/// Opens once, for every thread that waits for it or comes later.
#[derive(Default)]
struct Latch(Mutex<bool>, Condvar);

impl Latch {
    fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }

    /// Waits until it is open, at most `patience`; whether it is.
    fn wait(&self, patience: Duration) -> bool {
        let open = self.0.lock().unwrap();
        let (open, _) = self
            .1
            .wait_timeout_while(open, patience, |open| !*open)
            .unwrap();
        *open
    }
}

/// A post-processing that says when it began and answers, as `answers`
/// does, only once `go` is open.
struct WaitingPostProcessing {
    answers: Arc<FakePostProcessing>,
    began: Latch,
    go: Arc<Latch>,
}

impl JobPostProcessing for WaitingPostProcessing {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        self.began.open();
        self.go.wait(Duration::from_secs(10));
        self.answers.post_process(
            settings,
            transcription,
            post_process,
            context,
            prompt_ids,
            spoken_instruction,
        )
    }
}

/// How long a thread held back before it tells `Queued` gives the job
/// thread to take the job first.
const HELD_BACK: Duration = Duration::from_secs(1);

/// A sink that holds back the thread about to tell that `entry`'s job is
/// queued, as the system may take any thread off its processor there. It
/// opens `go`, which lets the job at work end, and passes `Queued` on
/// only once the job thread told `entry`'s job at work, or after
/// [`HELD_BACK`].
struct HoldsQueuedBack {
    events: Arc<RecordingSink>,
    entry: Mutex<Option<i64>>,
    go: Arc<Latch>,
    /// Open once the job thread told a state of `entry`'s job.
    at_work: Latch,
    /// Open once `Queued` went on to `events`.
    told: Latch,
}

impl EventSink for HoldsQueuedBack {
    fn send(&self, event: CoreEvent) {
        let held = *self.entry.lock().unwrap();
        let ours = matches!(
            &event,
            CoreEvent::TranscriptionJob { entry_id, .. } if Some(*entry_id) == held
        );
        if !ours {
            self.events.send(event);
        } else if matches!(&event, CoreEvent::TranscriptionJob { status: Queued, .. }) {
            self.go.open();
            self.at_work.wait(HELD_BACK);
            self.events.send(event);
            self.told.open();
        } else {
            self.events.send(event);
            self.at_work.open();
            // The job goes on only once `Queued` is told, so the states
            // come in the same order every time.
            self.told.wait(HELD_BACK);
        }
    }
}

/// What [`jobs_without_the_app`] built.
struct Jobs {
    jobs: Arc<TranscriptionJobManager>,
    history: Arc<HistoryManager>,
    entry_id: i64,
    events: Arc<RecordingSink>,
    fakes: Fakes,
    /// The work an update's restart waits for and holds off.
    work: danywhere_core::updates::install::AppWork,
}

/// A job manager without the app over a History in `dir` that holds one
/// dictation, "hello world".
fn jobs_without_the_app(dir: &Path, post_processing: Arc<FakePostProcessing>) -> Jobs {
    let events = Arc::new(RecordingSink::default());
    jobs_telling(dir, post_processing, events.clone(), events)
}

/// [`jobs_without_the_app`] whose job manager tells its states to `sink`,
/// which passes them on to `events`.
fn jobs_telling(
    dir: &Path,
    post_processing: Arc<dyn JobPostProcessing>,
    sink: Arc<dyn EventSink>,
    events: Arc<RecordingSink>,
) -> Jobs {
    let history = Arc::new(
        HistoryManager::open(
            &dir.join("history"),
            Arc::new(RecordingSink::default()),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .expect("open history"),
    );
    let entry = history
        .save_entry(
            "a.opus".to_string(),
            "hello world".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save");
    let (transcription, fakes) = manager(&dir.join("app"));
    let work = danywhere_core::updates::install::AppWork::default();
    let jobs = TranscriptionJobManager::new(JobHost {
        history: history.clone(),
        transcription: Arc::new(transcription),
        settings: fakes.settings.clone(),
        events: sink,
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing,
        work: work.clone(),
    });
    Jobs {
        jobs,
        history,
        entry_id: entry.id,
        events,
        fakes,
        work,
    }
}

/// The states of `entry_id`'s job told to `events` until it ended (at
/// most 10 s).
fn states_until_done(events: &RecordingSink, entry_id: i64) -> Vec<TranscriptionJobStatus> {
    let mut states = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        for event in events.take() {
            if let CoreEvent::TranscriptionJob {
                entry_id: id,
                status,
            } = event
            {
                if id == entry_id {
                    states.push(status);
                }
            }
        }
        if states
            .last()
            .is_some_and(|state| !matches!(state, Queued | PostProcessing))
        {
            return states;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("the job didn't end: {states:?}");
}

fn top_text(history: &HistoryManager, id: i64) -> String {
    let entry = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .expect("read")
        .expect("the entry");
    entry.versions.last().expect("a version").text.clone()
}

#[test]
fn a_post_processing_job_puts_its_text_on_top_without_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(*post.given.lock().unwrap(), vec!["hello world"]);
    assert_eq!(top_text(&built.history, built.entry_id), "Hello, world.");
    assert_eq!(
        built.fakes.notices.take(),
        vec![NoticeCall::Clear(NoticeSource::File, None)]
    );
    assert!(built
        .fakes
        .surface
        .take()
        .contains(&SurfaceCall::RefreshTray));
}

/// DanyWhere: the job keeps with the entry what its post-processing
/// says became of the context from earlier dictations.
#[test]
fn a_post_processing_job_keeps_what_became_of_the_context() {
    let dir = tempfile::tempdir().unwrap();
    let outcome = EntryContextOutcome::NotAsked;
    let post = FakePostProcessing::saying(Some("Hello, world."), Some(outcome.clone()));
    let built = jobs_without_the_app(dir.path(), post);

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );
    let entry = danywhere_core::runtime::block_on(built.history.get_entry_by_id(built.entry_id))
        .expect("read")
        .expect("the entry");
    assert_eq!(entry.window_context.context_outcome, Some(outcome));
}

#[test]
fn a_failed_post_processing_job_raises_its_notice_without_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(top_text(&built.history, built.entry_id), "hello world");
    // DanyWhere: the entry keeps whom the request went to, for History's
    // line "Sent" (`failed_request`).
    assert_eq!(
        failed_requests_of(&built.history, built.entry_id),
        vec![FailedRequest {
            from_history: true,
            ..sent_to_provider()
        }]
    );
    let raised = post_process_failure_notice(&PostProcessFailure::unknown(), false, None);
    assert_eq!(raised.code, NoticeCode::HistoryPostProcessFailed);
    assert_eq!(
        built.fakes.notices.take(),
        vec![
            NoticeCall::Clear(NoticeSource::File, None),
            NoticeCall::Raise(raised)
        ]
    );
}

#[test]
fn a_job_queued_as_another_ends_is_told_queued_before_it_is_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let go = Arc::new(Latch::default());
    let post = Arc::new(WaitingPostProcessing {
        answers: FakePostProcessing::answering(Some("Hello, world.")),
        began: Latch::default(),
        go: go.clone(),
    });
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(HoldsQueuedBack {
        events: events.clone(),
        entry: Mutex::default(),
        go,
        at_work: Latch::default(),
        told: Latch::default(),
    });
    let built = jobs_telling(dir.path(), post.clone(), sink.clone(), events);
    let second = built
        .history
        .save_entry(
            "b.opus".to_string(),
            "good morning".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save")
        .id;

    // The job thread is at work on the first job, so it isn't waiting to
    // be woken for the next one.
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert!(
        post.began.wait(Duration::from_secs(10)),
        "the first job is at work"
    );

    // The second job comes as the first one ends: the thread that put it
    // into the queue is held back where it tells so, long enough for the
    // job thread to take the job first if `queue` lets it.
    *sink.entry.lock().unwrap() = Some(second);
    built
        .jobs
        .reprocess(second, ReprocessMode::PostProcess, None);

    assert_eq!(
        states_until_done(&built.events, second),
        vec![Queued, PostProcessing, Finished]
    );
}

/// A window that opens while jobs run hears only of what follows; it asks
/// which there are, each in the state told last, and an ended one is none.
#[test]
fn a_window_opened_later_learns_of_the_jobs_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let go = Arc::new(Latch::default());
    let post = Arc::new(WaitingPostProcessing {
        answers: FakePostProcessing::answering(Some("Hello, world.")),
        began: Latch::default(),
        go: go.clone(),
    });
    let events = Arc::new(RecordingSink::default());
    let built = jobs_telling(dir.path(), post.clone(), events.clone(), events);
    let first = built.entry_id;
    let second = built
        .history
        .save_entry(
            "b.opus".to_string(),
            "good morning".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save")
        .id;
    assert_eq!(built.jobs.under_way(), []);

    built
        .jobs
        .reprocess(first, ReprocessMode::PostProcess, None);
    assert!(post.began.wait(Duration::from_secs(10)), "at work");
    built
        .jobs
        .reprocess(second, ReprocessMode::PostProcess, None);
    assert_eq!(
        built.jobs.under_way(),
        [(first, PostProcessing), (second, Queued)]
    );

    built.jobs.cancel(second);
    assert_eq!(built.jobs.under_way(), [(first, PostProcessing)]);
    go.open();
    assert_eq!(
        states_until_done(&built.events, first),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(built.jobs.under_way(), []);
}

/// A sink that holds back the thread about to tell that `entry`'s job is
/// finished, the first time once `requeue` is set, as the system may take
/// any thread off its processor there: meanwhile `requeue` puts the same
/// entry into the queue again on a thread of its own. `Finished` goes on
/// once that told `Queued`, or after [`HELD_BACK`].
#[derive(Default)]
struct HoldsFinishedBack {
    events: Arc<RecordingSink>,
    entry: Mutex<Option<i64>>,
    requeue: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Open once `Queued` of `entry` went on to `events` after the hold
    /// began.
    queued: Latch,
}

impl HoldsFinishedBack {
    /// Holds `entry`'s next `Finished` back while `requeue` runs.
    fn requeue_as_finished_is_told(&self, entry: i64, requeue: impl FnOnce() + Send + 'static) {
        *self.entry.lock().unwrap() = Some(entry);
        *self.requeue.lock().unwrap() = Some(Box::new(requeue));
    }
}

impl EventSink for HoldsFinishedBack {
    fn send(&self, event: CoreEvent) {
        let held = *self.entry.lock().unwrap();
        let status = match &event {
            CoreEvent::TranscriptionJob { entry_id, status } if Some(*entry_id) == held => {
                Some(status.clone())
            }
            _ => None,
        };
        match status {
            Some(Finished) => {
                if let Some(requeue) = self.requeue.lock().unwrap().take() {
                    thread::spawn(requeue);
                    self.queued.wait(HELD_BACK);
                }
                self.events.send(event);
            }
            Some(Queued) => {
                self.events.send(event);
                self.queued.open();
            }
            _ => self.events.send(event),
        }
    }
}

/// The first `count` states of `entry_id`'s job told to `events` (at most
/// 10 s).
fn states_of(events: &RecordingSink, entry_id: i64, count: usize) -> Vec<TranscriptionJobStatus> {
    let mut states = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while states.len() < count && Instant::now() < deadline {
        for event in events.take() {
            if let CoreEvent::TranscriptionJob {
                entry_id: id,
                status,
            } = event
            {
                if id == entry_id {
                    states.push(status);
                }
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    states
}

/// A job's end is told before its entry can be queued again: an entry
/// queued again right as its job ends is told finished and then queued,
/// never queued and then finished while it waits.
#[test]
fn an_entry_queued_again_as_its_job_ends_is_told_finished_before_queued() {
    let dir = tempfile::tempdir().unwrap();
    let go = Arc::new(Latch::default());
    let post = Arc::new(WaitingPostProcessing {
        answers: FakePostProcessing::answering(Some("Hello, world.")),
        began: Latch::default(),
        go: go.clone(),
    });
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(HoldsFinishedBack {
        events: events.clone(),
        ..Default::default()
    });
    let built = jobs_telling(dir.path(), post.clone(), sink.clone(), events);
    let id = built.entry_id;

    built.jobs.reprocess(id, ReprocessMode::PostProcess, None);
    assert!(
        post.began.wait(Duration::from_secs(10)),
        "the job is at work"
    );
    let jobs = Arc::clone(&built.jobs);
    sink.requeue_as_finished_is_told(id, move || {
        jobs.reprocess(id, ReprocessMode::PostProcess, None)
    });
    go.open();

    assert_eq!(
        states_of(&built.events, id, 6),
        vec![
            Queued,
            PostProcessing,
            Finished,
            Queued,
            PostProcessing,
            // The same answer again leaves the text as it was.
            TranscriptionJobStatus::Unchanged
        ]
    );
}

/// A queued job's cancel is told before its entry can be queued again,
/// as a deletion's cancel off the main thread may meet a queueing on it.
#[test]
fn an_entry_queued_again_as_its_queued_job_is_cancelled_is_told_finished_before_queued() {
    let dir = tempfile::tempdir().unwrap();
    let go = Arc::new(Latch::default());
    let post = Arc::new(WaitingPostProcessing {
        answers: FakePostProcessing::answering(Some("Hello, world.")),
        began: Latch::default(),
        go: go.clone(),
    });
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(HoldsFinishedBack {
        events: events.clone(),
        ..Default::default()
    });
    let built = jobs_telling(dir.path(), post.clone(), sink.clone(), events);
    let second = built
        .history
        .save_entry(
            "b.opus".to_string(),
            "good morning".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save")
        .id;

    // The first job holds the job thread, so the second one waits queued.
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert!(
        post.began.wait(Duration::from_secs(10)),
        "the job is at work"
    );
    built
        .jobs
        .reprocess(second, ReprocessMode::PostProcess, None);
    let jobs = Arc::clone(&built.jobs);
    sink.requeue_as_finished_is_told(second, move || {
        jobs.reprocess(second, ReprocessMode::PostProcess, None)
    });
    built.jobs.cancel(second);
    go.open();

    assert_eq!(
        states_of(&built.events, second, 5),
        vec![Queued, Finished, Queued, PostProcessing, Finished]
    );
}

/// A sink that, as a job's end of `entry` is told, takes what the notice
/// board got by then, as a listener that looks at the notices once a job
/// ended would find them.
#[derive(Default)]
struct LooksAtNoticesAtEnd {
    events: Arc<RecordingSink>,
    entry: Mutex<Option<i64>>,
    notices: Mutex<Option<Arc<danywhere_core::notice_board::testing::RecordingNotices>>>,
    /// What the board held as each end of `entry` was told.
    at_end: Mutex<Vec<Vec<NoticeCall>>>,
}

impl LooksAtNoticesAtEnd {
    fn watch(
        &self,
        entry: i64,
        notices: Arc<danywhere_core::notice_board::testing::RecordingNotices>,
    ) {
        *self.entry.lock().unwrap() = Some(entry);
        *self.notices.lock().unwrap() = Some(notices);
    }

    fn at_end(&self) -> Vec<Vec<NoticeCall>> {
        self.at_end.lock().unwrap().clone()
    }
}

impl EventSink for LooksAtNoticesAtEnd {
    fn send(&self, event: CoreEvent) {
        if let CoreEvent::TranscriptionJob { entry_id, status } = &event {
            let ends = !matches!(
                status,
                Queued | PostProcessing | TranscriptionJobStatus::Running { .. }
            );
            if ends && Some(*entry_id) == *self.entry.lock().unwrap() {
                if let Some(notices) = self.notices.lock().unwrap().as_ref() {
                    self.at_end.lock().unwrap().push(notices.take());
                }
            }
        }
        self.events.send(event);
    }
}

/// A job's notice is raised before its end is told: whoever waits for the
/// end and then looks at the notices finds the notice of that job, also
/// on a slow machine.
#[test]
fn a_failed_post_processing_s_notice_is_there_when_its_end_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(LooksAtNoticesAtEnd {
        events: events.clone(),
        ..Default::default()
    });
    let built = jobs_telling(
        dir.path(),
        FakePostProcessing::answering(None),
        sink.clone(),
        events,
    );
    sink.watch(built.entry_id, built.fakes.notices.clone());

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );

    let raised = post_process_failure_notice(&PostProcessFailure::unknown(), false, None);
    assert_eq!(
        sink.at_end(),
        vec![vec![
            NoticeCall::Clear(NoticeSource::File, None),
            NoticeCall::Raise(raised)
        ]]
    );
}

/// [`a_failed_post_processing_s_notice_is_there_when_its_end_is_told`] for
/// a job that fails: its notice is there when `Failed` is told.
#[test]
fn a_failed_job_s_notice_is_there_when_its_failure_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(LooksAtNoticesAtEnd {
        events: events.clone(),
        ..Default::default()
    });
    let built = jobs_telling(
        dir.path(),
        FakePostProcessing::answering(Some("Hello, world.")),
        sink.clone(),
        events,
    );
    // An entry History doesn't have: its job fails as it begins.
    let missing = built.entry_id + 1000;
    sink.watch(missing, built.fakes.notices.clone());

    built
        .jobs
        .reprocess(missing, ReprocessMode::PostProcess, None);
    let states = states_until_done(&built.events, missing);
    assert!(
        matches!(states.last(), Some(TranscriptionJobStatus::Failed { .. })),
        "{states:?}"
    );

    let at_end = sink.at_end();
    assert_eq!(at_end.len(), 1, "{at_end:?}");
    assert!(
        matches!(
            at_end[0].as_slice(),
            [NoticeCall::Raise(notice)] if notice.code == NoticeCode::HistoryPostProcessFailed
        ),
        "{at_end:?}"
    );
}

/// A job that worked clears the notice of the job before it before its
/// end is told.
#[test]
fn a_job_that_worked_cleared_the_notices_when_its_end_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(RecordingSink::default());
    let sink = Arc::new(LooksAtNoticesAtEnd {
        events: events.clone(),
        ..Default::default()
    });
    let built = jobs_telling(
        dir.path(),
        FakePostProcessing::answering(Some("Hello, world.")),
        sink.clone(),
        events,
    );
    sink.watch(built.entry_id, built.fakes.notices.clone());

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );

    assert_eq!(
        sink.at_end(),
        vec![vec![NoticeCall::Clear(NoticeSource::File, None)]]
    );
}

/// DanyWhere: stage 1 of the workflows, session 3: the wand post-processes
/// a dictation that ended with ⌃E "Auf Englisch" again with that prompt, as
/// it was dictated.
#[test]
fn the_wand_post_processes_again_with_the_prompt_of_the_end_it_took() {
    use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
    use danywhere_core::settings::LLMPrompt;
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());
    let mut settings = danywhere_core::settings::load(&*built.fakes.settings);
    settings.post_process_prompts.push(LLMPrompt {
        id: "prompt_1797000000001".to_string(),
        name: "Auf Englisch".to_string(),
        prompt: "Translate into English.".to_string(),
    });
    built
        .fakes
        .settings
        .write(serde_json::to_value(&settings).unwrap());
    let entry = built
        .history
        .save_entry_with_record(
            "b.opus".to_string(),
            "hallo Welt".to_string(),
            true,
            None,
            Default::default(),
            None,
            Some(DictationRecord {
                end: Some(RecordedEnd {
                    id: "end_1797000000002".to_string(),
                    name: "Auf Englisch".to_string(),
                    shortcut: "ctrl+e".to_string(),
                    prompt_id: "prompt_1797000000001".to_string(),
                    ended_through: None,
                }),
                ..Default::default()
            }),
        )
        .expect("save");

    built
        .jobs
        .reprocess(entry.id, ReprocessMode::PostProcess, None);

    assert_eq!(
        states_until_done(&built.events, entry.id),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(*post.given.lock().unwrap(), vec!["hallo Welt"]);
    assert_eq!(
        *post.instructions.lock().unwrap(),
        vec![Some("Translate into English.".to_string())]
    );
}

// DanyWhere: a transcribed file's recording takes its name by an empty file
// (`recording::names::take_recording_name`) and replaces it.
#[test]
fn two_files_transcribed_in_a_row_keep_a_recording_each_and_nothing_beside() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));
    let tone = |n: usize| -> Vec<f32> { (0..n).map(|i| 0.3 * (i as f32 * 0.07).sin()).collect() };
    let mut entries = Vec::new();
    for samples in [8_000, 12_000] {
        let file = dir.path().join(format!("talk-{samples}.wav"));
        danywhere_storage::recording::save_wav_file(&file, &tone(samples)).expect("the file");
        entries.push((built.jobs.transcribe_file(file).expect("queued"), samples));
    }
    let recordings = built.history.recordings_dir();
    for (entry, samples) in &entries {
        assert!(
            entry.file_name.starts_with("handy-file-"),
            "{}",
            entry.file_name
        );
        let read =
            danywhere_storage::recording::read_recording_samples(recordings.join(&entry.file_name))
                .expect("its recording");
        assert_eq!(read.len(), *samples, "{}", entry.file_name);
    }
    assert_ne!(entries[0].0.file_name, entries[1].0.file_name);
    let mut files: Vec<String> = std::fs::read_dir(recordings)
        .expect("the recordings")
        .map(|e| {
            e.expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    files.sort();
    let mut expected: Vec<String> = entries.iter().map(|(e, _)| e.file_name.clone()).collect();
    expected.sort();
    assert_eq!(files, expected, "no .partial and no empty file left");
}

/// DanyWhere: the wand post-processes an entry with the collected context
/// it keeps, those that went along with its dictation, whatever the
/// collection holds now; an entry that keeps none sends none.
#[test]
fn the_wand_sends_the_pieces_the_entry_keeps() {
    use danywhere_core::collected_context::ContextPiece;
    let kept = vec![
        ContextPiece {
            text: "Abholung Paket 4711 bis Freitag".to_string(),
            app: Some("Paketdienst".to_string()),
        },
        ContextPiece {
            text: "Tür hinten links".to_string(),
            app: None,
        },
    ];
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());
    let without = built
        .history
        .save_entry(
            "b.opus".to_string(),
            "hello again".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save")
        .id;
    built
        .history
        .record_entry_pieces(built.entry_id, &kept)
        .expect("kept");

    for id in [built.entry_id, without] {
        built.jobs.reprocess(id, ReprocessMode::PostProcess, None);
        assert_eq!(
            states_until_done(&built.events, id),
            vec![Queued, PostProcessing, Finished]
        );
    }
    assert_eq!(*post.pieces.lock().unwrap(), vec![kept.clone(), Vec::new()]);
    // The entry keeps them; the other gains none.
    assert_eq!(built.history.entry_pieces(built.entry_id).unwrap(), kept);
    assert!(built.history.entry_pieces(without).unwrap().is_empty());
}

/// DanyWhere: the wand sends the selection an entry from a build before
/// kept as its last piece, with its application, where the entry was
/// dictated with context, and History notes it as sent; one dictated
/// without sends none and stays unsent.
#[test]
fn the_wand_sends_the_selection_an_entry_kept_as_its_last_piece() {
    use danywhere_core::collected_context::ContextPiece;
    let selection = danywhere_core::history_entry::EntrySelection {
        text: "Hättest du Donnerstag Zeit?".to_string(),
        chars: 27,
        truncated: true,
        app_name: Some("Mail".to_string()),
        sent_at: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());
    let without = built
        .history
        .save_entry(
            "b.opus".to_string(),
            "hello again".to_string(),
            false,
            None,
            Default::default(),
        )
        .expect("save")
        .id;
    built
        .history
        .record_entry_context(built.entry_id, None, &[], Some(&[]))
        .expect("context");
    for id in [built.entry_id, without] {
        built
            .history
            .record_entry_selection(id, &selection)
            .expect("selection");
    }
    for id in [built.entry_id, without] {
        built.jobs.reprocess(id, ReprocessMode::PostProcess, None);
        assert_eq!(
            states_until_done(&built.events, id),
            vec![Queued, PostProcessing, Finished]
        );
    }
    assert_eq!(
        *post.pieces.lock().unwrap(),
        vec![
            vec![ContextPiece {
                text: "Hättest du Donnerstag Zeit?".to_string(),
                app: Some("Mail".to_string()),
            }],
            Vec::new()
        ]
    );
    let sent_at = |id: i64| {
        danywhere_core::runtime::block_on(built.history.get_entry_by_id(id))
            .expect("read")
            .expect("the entry")
            .selection
            .expect("its selection")
            .sent_at
    };
    assert!(sent_at(built.entry_id).is_some());
    assert_eq!(sent_at(without), None);
    // Neither entry keeps it among its pieces.
    assert!(built
        .history
        .entry_pieces(built.entry_id)
        .unwrap()
        .is_empty());
}

/// DanyWhere: a "Transcribe Again" that fails because the server didn't
/// take the recording keeps why it didn't this time, not the reason the
/// dictation had: History names the reason of the last try. Here the
/// person has since left the server's way: no server is in use any more.
#[test]
fn a_try_that_fails_keeps_its_own_reason() {
    use danywhere_core::dictation_record::DictationRecord;
    use danywhere_core::server_dictation::ServerNeeded;
    let dir = tempfile::tempdir().unwrap();
    let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));
    // A model of the catalog's whose files aren't on this computer.
    let model = danywhere_core::catalog::CATALOG
        .iter()
        .find(|descriptor| {
            descriptor
                .id
                .starts_with("handy-computer/parakeet-ultra-gguf/")
        })
        .expect("Parakeet Ultra")
        .id
        .clone();
    let mut settings = danywhere_core::settings::load(&*built.fakes.settings);
    settings.selected_model = model;
    built
        .fakes
        .settings
        .write(serde_json::to_value(&settings).unwrap());
    let tone: Vec<f32> = (0..16_000).map(|i| 0.3 * (i as f32 * 0.07).sin()).collect();
    danywhere_storage::recording::save_wav_file(
        built.history.recordings_dir().join("c.wav"),
        &tone,
    )
    .expect("the recording");
    let entry = built
        .history
        .save_entry_with_record(
            "c.wav".to_string(),
            String::new(),
            false,
            None,
            Default::default(),
            None,
            Some(DictationRecord {
                server_needed: Some(ServerNeeded::NotSignedIn),
                not_transcribed: true,
                ..Default::default()
            }),
        )
        .expect("save");

    built
        .jobs
        .reprocess(entry.id, ReprocessMode::Transcribe, None);
    let mut states = Vec::new();
    while !matches!(
        states.last(),
        Some(TranscriptionJobStatus::Failed { .. } | Finished)
    ) {
        states.extend(states_until_done(&built.events, entry.id));
    }
    assert!(
        matches!(states.last(), Some(TranscriptionJobStatus::Failed { .. })),
        "{states:?}"
    );

    let record = danywhere_core::runtime::block_on(built.history.get_entry_by_id(entry.id))
        .expect("read")
        .expect("the entry")
        .dictation
        .expect("its record");
    assert_eq!(record.server_needed, Some(ServerNeeded::NoServer));
    assert!(!record.not_transcribed, "it was tried");
}

/// DanyWhere: an entry never transcribed whose try fails says from then on
/// that it failed, whatever failed; post-processing that fails tries no
/// transcription.
#[test]
fn a_try_that_fails_ends_that_an_entry_was_never_transcribed() {
    use danywhere_core::dictation_record::DictationRecord;
    let dir = tempfile::tempdir().unwrap();
    let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));
    for (mode, tried) in [
        (ReprocessMode::Transcribe, true),
        (ReprocessMode::PostProcess, false),
    ] {
        // Its recording is gone, so nothing can be heard of it.
        let entry = built
            .history
            .save_entry_with_record(
                format!("gone-{tried}.wav"),
                String::new(),
                false,
                None,
                Default::default(),
                None,
                Some(DictationRecord {
                    not_transcribed: true,
                    ..Default::default()
                }),
            )
            .expect("save");
        built.jobs.reprocess(entry.id, mode, None);
        let mut states = Vec::new();
        while !matches!(
            states.last(),
            Some(TranscriptionJobStatus::Failed { .. } | Finished)
        ) {
            states.extend(states_until_done(&built.events, entry.id));
        }
        let record = danywhere_core::runtime::block_on(built.history.get_entry_by_id(entry.id))
            .expect("read")
            .expect("the entry")
            .dictation
            .unwrap_or_default();
        assert_eq!(record.not_transcribed, !tried, "{states:?}");
    }
}

/// DanyWhere: the wand on an entry whose dictation put text pieces in with
/// what was spoken sends them again, and its step counts them for History's
/// line "Sent".
#[test]
fn the_wand_counts_the_text_pieces_it_sent_for_the_line_sent() {
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());
    built
        .history
        .record_entry_text_pieces(
            built.entry_id,
            &danywhere_core::history_entry::EntryTextPieces {
                pieces: vec![danywhere_core::history_entry::EntryTextPiece {
                    text: "Der Vertrag läuft bis März.".to_string(),
                    app: Some("Mail".to_string()),
                    taken_at_ms: 500,
                    piece_id: Some("piece_1".to_string()),
                    recording_place: None,
                    text_place: None,
                    text_checksum: None,
                }],
                spoken_from_ms: 1_000,
                last_text: false,
                after: None,
            },
        )
        .expect("kept");
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(
        *post.given.lock().unwrap(),
        vec!["Der Vertrag läuft bis März.\n\nhello world"]
    );
    // Each part goes to the model by itself.
    assert_eq!(
        *post.text_parts.lock().unwrap(),
        vec![vec![
            danywhere_core::context_collection::TextPart {
                kind: danywhere_core::context_collection::PartKind::Piece {
                    app: Some("Mail".to_string()),
                },
                text: "Der Vertrag läuft bis März.".to_string(),
            },
            danywhere_core::context_collection::TextPart {
                kind: danywhere_core::context_collection::PartKind::Spoken,
                text: "hello world".to_string(),
            },
        ]]
    );
    let entry = danywhere_core::runtime::block_on(built.history.get_entry_by_id(built.entry_id))
        .expect("read")
        .expect("the entry");
    let step = entry
        .versions
        .last()
        .and_then(|version| version.steps.last())
        .expect("a step");
    assert_eq!(step.text_pieces, 1);
}

/// DanyWhere: the wand on an entry whose dictation cut its recording at a
/// text piece sends the piece between the two spoken parts, as the
/// dictation did, and not behind what was spoken.
#[test]
fn the_wand_sends_a_piece_in_a_cut_recording_where_it_was_spoken() {
    use danywhere_core::context_collection::{PartKind, TextPart};
    let dir = tempfile::tempdir().unwrap();
    let post = FakePostProcessing::answering(Some("Hello, world."));
    let built = jobs_without_the_app(dir.path(), post.clone());
    built
        .history
        .record_entry_text_pieces(
            built.entry_id,
            &danywhere_core::history_entry::EntryTextPieces {
                pieces: vec![danywhere_core::history_entry::EntryTextPiece {
                    text: "dear reader".to_string(),
                    app: Some("Mail".to_string()),
                    taken_at_ms: 1_500,
                    piece_id: Some("piece_1".to_string()),
                    recording_place: Some(8_000),
                    // After "hello" in "hello world".
                    text_place: Some(5),
                    text_checksum: Some(danywhere_core::history_entry::transcript_checksum(
                        "hello world",
                    )),
                }],
                spoken_from_ms: 1_000,
                last_text: false,
                after: None,
            },
        )
        .expect("kept");
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(*post.given.lock().unwrap(), vec!["hello dear reader world"]);
    let part = |kind, text: &str| TextPart {
        kind,
        text: text.to_string(),
    };
    assert_eq!(
        *post.text_parts.lock().unwrap(),
        vec![vec![
            part(PartKind::Spoken, "hello"),
            part(
                PartKind::Piece {
                    app: Some("Mail".to_string())
                },
                "dear reader"
            ),
            part(PartKind::Spoken, "world"),
        ]]
    );
}

/// DanyWhere: while an update's restart holds work off, History takes no
/// new job and no file, and says why, rather than lose them when the
/// process ends; once let go, both go on.
#[test]
fn no_job_and_no_file_is_taken_while_an_update_holds_work_off() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));
    let file = dir.path().join("talk.wav");
    let tone: Vec<f32> = (0..8_000).map(|i| 0.3 * (i as f32 * 0.07).sin()).collect();
    danywhere_storage::recording::save_wav_file(&file, &tone).expect("the file");
    built.fakes.notices.take();

    assert!(built.work.hold_if_idle());
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert!(!built.jobs.at_work(), "not queued");
    assert_eq!(
        built.fakes.notices.take(),
        vec![NoticeCall::Raise(Notice::new(
            NoticeCode::RestartingForUpdate,
            NoticeSource::File
        ))]
    );
    assert!(built.jobs.transcribe_file(file.clone()).is_err());
    assert!(
        std::fs::read_dir(built.history.recordings_dir())
            .map(|dir| dir.count())
            .unwrap_or(0)
            == 0,
        "no recording saved for the file"
    );

    built.work.release();
    assert!(built.jobs.transcribe_file(file).is_ok());
    assert!(!built.work.at_work(), "the file's work ended once queued");
}

/// The entry is cleared while its post-processing is under way: the job
/// ends with the sentence it has for an entry that is gone, and doesn't
/// bring it back.
#[test]
fn a_job_whose_entry_was_cleared_meanwhile_says_that_it_is_gone() {
    use danywhere_core::history_clear::{ClearRequest, ClearScope};
    let dir = tempfile::tempdir().unwrap();
    let go = Arc::new(Latch::default());
    let post = Arc::new(WaitingPostProcessing {
        answers: FakePostProcessing::answering(Some("Hello, world.")),
        began: Latch::default(),
        go: go.clone(),
    });
    let events = Arc::new(RecordingSink::default());
    let built = jobs_telling(dir.path(), post.clone(), events.clone(), events);
    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert!(post.began.wait(Duration::from_secs(10)));
    let request = ClearRequest {
        scope: ClearScope::All,
        include_saved: true,
        recordings_only: false,
        counted_up_to: None,
    };
    let cleared = built.history.hide_for_clearing(&request).unwrap();
    assert_eq!(cleared.expect("it took the entry").count, 1);
    go.open();

    let error = format!("History entry {} not found", built.entry_id);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![
            Queued,
            PostProcessing,
            TranscriptionJobStatus::Failed { error }
        ]
    );
    let entry = danywhere_core::runtime::block_on(built.history.get_entry_by_id(built.entry_id));
    assert!(entry.expect("read").is_none());
}

/// DanyWhere: ✨ on a version that others change at any time.
mod any_time;

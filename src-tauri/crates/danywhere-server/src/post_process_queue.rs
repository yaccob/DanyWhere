//! DanyWhere Server: the post-processing the server holds
//! ([`PostProcessing`] for every session).
//!
//! - **a queue per model of its own:** a thread per model runs its jobs one
//!   after the other, in the order they came. A job that has to wait is told
//!   how many are before it, and again whenever that changes. Only so many
//!   may wait; the next one is refused. Two models run side by side.
//! - **a warm-up never waits:** on a free model it runs on the model's
//!   thread like a job; a busy model refuses it.
//! - **a job for a provider waits for nothing here:** it runs on a thread
//!   of its own, if the server hands jobs on to that provider at all.
//!
//! A cancel takes a waiting job out of its queue and tells one under way to
//! stop; either way nothing more is said of it. How long a job waited and
//! ran, the queue measures.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use danywhere_core::post_process_job::{Job, JobDone, JobModel};
use danywhere_core::server_protocol::{ErrorCode, OfferedLlm, PostProcessOffer};
use danywhere_core::settings::Secret;
use log::warn;

use crate::post_process::{
    Forwarder, JobError, JobEvent, JobEvents, JobFailed, OwnModel, PostProcessing, TakenJob,
};

/// A model of the server's own that post-processes.
pub struct OwnLlm {
    /// Its id, as the offer names it.
    pub id: String,
    pub model: Arc<dyn OwnModel>,
}

/// What the server hands on, and to whom.
pub struct Forwarding {
    pub forwarder: Arc<dyn Forwarder>,
    /// The providers a job may be handed on to, by their ids.
    pub providers: Vec<String>,
}

/// The limits the queue's offer names; 0 where there is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueLimits {
    /// How many jobs may wait for one model, the one under way not counted.
    pub waiting: u32,
    /// The largest message of a post-processing, in bytes. The sessions
    /// keep to it; the queue only names it in its offer.
    pub request_bytes: u32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `time` in milliseconds.
fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// Hands `event` to a sink; whether the sink took it. A sink that panics
/// takes no thread of the queue with it.
fn deliver(events: &mut JobEvents, event: JobEvent) -> bool {
    catch_unwind(AssertUnwindSafe(|| events(event))).is_ok()
}

/// One job or warm-up that was taken: where its events go, and whether it
/// was cancelled.
struct Ticket {
    /// Where its events go; `None` once it has had its last one or was
    /// cancelled.
    sink: Mutex<Option<JobEvents>>,
    /// Set by a cancel, for whoever runs the job to look at.
    cancelled: AtomicBool,
}

impl Ticket {
    fn new(events: JobEvents) -> Arc<Self> {
        Arc::new(Self {
            sink: Mutex::new(Some(events)),
            cancelled: AtomicBool::new(false),
        })
    }

    /// Tells the job something that isn't its last event.
    fn tell(&self, event: JobEvent) {
        let mut sink = lock(&self.sink);
        if let Some(events) = sink.as_mut() {
            if !deliver(events, event) {
                *sink = None;
            }
        }
    }

    /// Tells the job its last event. Under the sink's lock, so that a
    /// cancel that has returned is followed by nothing.
    fn answer(&self, event: JobEvent) {
        let mut sink = lock(&self.sink);
        if let Some(mut events) = sink.take() {
            deliver(&mut events, event);
        }
    }

    /// From now on nothing is said of the job, and whoever runs it is told
    /// to stop.
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        *lock(&self.sink) = None;
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// What a model's thread is asked for.
enum Task {
    Run(Job),
    Warm(Job),
}

/// A job or a warm-up on its way to a model's thread.
struct Work {
    ticket: Arc<Ticket>,
    task: Task,
    /// When it was handed in.
    since: Instant,
}

/// A job that waits for its model.
struct Waiting {
    work: Work,
    /// The place it was told last.
    told: u32,
}

/// A model's queue.
#[derive(Default)]
struct LaneState {
    /// A job or a warm-up is under way, or handed to the thread: whatever
    /// comes now has to wait.
    busy: bool,
    /// What the thread takes next.
    next: Option<Work>,
    /// The jobs that wait, in the order they came. None waits for a model
    /// that isn't busy.
    waiting: VecDeque<Waiting>,
    /// The queue is gone, or its thread never started: nothing more is
    /// taken or run.
    closed: bool,
}

impl LaneState {
    /// Tells every job that waits its place, where it changed: the jobs
    /// before it and the one under way.
    fn tell_places(&mut self) {
        for (before, waiting) in self.waiting.iter_mut().enumerate() {
            let place = u32::try_from(before + 1).unwrap_or(u32::MAX);
            if waiting.told != place {
                waiting.told = place;
                waiting.work.ticket.tell(JobEvent::Queued(place));
            }
        }
    }

    /// What was under way is over: the first that waits is the thread's
    /// next, and those behind it move up.
    fn move_up(&mut self) {
        match self.waiting.pop_front() {
            Some(first) => self.next = Some(first.work),
            None => self.busy = false,
        }
        self.tell_places();
    }
}

/// A model's queue, and what wakes its thread.
#[derive(Default)]
struct Lane {
    state: Mutex<LaneState>,
    /// Wakes the thread: there is work, or the queue is gone.
    wake: Condvar,
}

impl Lane {
    /// Takes a cancelled job out of the queue, if it waits there; those
    /// behind it move up.
    fn leave(&self, ticket: &Arc<Ticket>) {
        let mut state = lock(&self.state);
        let place = state
            .waiting
            .iter()
            .position(|waiting| Arc::ptr_eq(&waiting.work.ticket, ticket));
        if let Some(place) = place {
            state.waiting.remove(place);
            state.tell_places();
        }
    }
}

/// What a model or a forwarder gave: a job's text, nothing for a warm-up,
/// or why it failed; the outer `Err`: it panicked.
type Ran = thread::Result<Result<Option<JobDone>, JobError>>;

/// The last event of what ran, with how long it waited and ran.
fn last_event(ran: Ran, waited_ms: u64, ms: u64) -> JobEvent {
    let failed = |code, reason, status, answer| {
        JobEvent::Failed(JobFailed {
            code,
            reason,
            status,
            answer,
            waited_ms,
            ms,
        })
    };
    match ran {
        // The times are the queue's to say, whatever the model said.
        Ok(Ok(Some(done))) => JobEvent::Done(JobDone {
            waited_ms,
            ms,
            ..done
        }),
        Ok(Ok(None)) => JobEvent::Warmed { ms },
        Ok(Err(JobError {
            failure,
            status,
            answer,
        })) => failed(ErrorCode::PostProcessFailed, Some(failure), status, answer),
        Err(_) => failed(ErrorCode::EngineFailed, None, None, None),
    }
}

/// What a model's thread works with.
struct Worker {
    id: String,
    model: Arc<dyn OwnModel>,
    lane: Arc<Lane>,
}

impl Worker {
    /// Runs what the queue hands over, one after the other, until the queue
    /// is gone.
    fn work(self) {
        while let Some(work) = self.next() {
            let waited_ms = millis(work.since.elapsed());
            let began = Instant::now();
            // A job cancelled before its turn isn't run.
            let ran = (!work.ticket.is_cancelled()).then(|| self.run(&work));
            let ms = millis(began.elapsed());
            // The queue moves up before the job has its last event: whoever
            // hears that a job is over finds the model free, or busy with
            // the next one.
            lock(&self.lane.state).move_up();
            if let Some(ran) = ran {
                work.ticket.answer(last_event(ran, waited_ms, ms));
            }
        }
    }

    /// Waits for the next work; `None` once the queue is gone.
    fn next(&self) -> Option<Work> {
        let mut state = lock(&self.lane.state);
        loop {
            if state.closed {
                return None;
            }
            if let Some(work) = state.next.take() {
                return Some(work);
            }
            state = self
                .lane
                .wake
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Has the model do `work`. A model that panics fails its job, and the
    /// thread goes on.
    fn run(&self, work: &Work) -> Ran {
        let cancelled = &work.ticket.cancelled;
        let ran = catch_unwind(AssertUnwindSafe(|| match &work.task {
            Task::Run(job) => self.model.run(job, cancelled).map(Some),
            Task::Warm(job) => self.model.warm(job, cancelled).map(|()| None),
        }));
        if ran.is_err() {
            warn!(
                "Post-processing model {}: it panicked; its job fails, and its queue goes on",
                self.id
            );
        }
        ran
    }
}

/// The post-processing the server holds. Dropping it ends its models'
/// threads, each after what it has under way.
pub struct PostProcessQueue {
    /// The server's own models by their ids, each with its queue.
    lanes: Vec<(String, Arc<Lane>)>,
    forwarding: Option<Forwarding>,
    limits: QueueLimits,
}

impl PostProcessQueue {
    /// The queue of these models, handing on what `forwarding` allows. Each
    /// model has its thread from now on.
    pub fn new(models: Vec<OwnLlm>, forwarding: Option<Forwarding>, limits: QueueLimits) -> Self {
        let lanes = models
            .into_iter()
            .map(|model| {
                let lane = Arc::new(Lane::default());
                let worker = Worker {
                    id: model.id.clone(),
                    model: model.model,
                    lane: Arc::clone(&lane),
                };
                let spawned = thread::Builder::new()
                    // A thread's name holds no NUL.
                    .name(format!("llm-{}", model.id.replace('\0', "")))
                    .spawn(move || worker.work());
                if let Err(error) = spawned {
                    // Its jobs are refused ([`PostProcessQueue::queue`]).
                    warn!(
                        "Post-processing model {}: its queue has no thread ({error})",
                        model.id
                    );
                    lock(&lane.state).closed = true;
                }
                (model.id, lane)
            })
            .collect();
        Self {
            lanes,
            forwarding,
            limits,
        }
    }

    /// Hands `task` to the model `id` of the server's own: to its thread at
    /// once when the model is free, into its queue otherwise.
    fn queue(&self, id: &str, task: Task, events: JobEvents) -> Result<TakenJob, ErrorCode> {
        let Some((_, lane)) = self.lanes.iter().find(|(own, _)| own == id) else {
            return Err(ErrorCode::UnknownModel);
        };
        let mut state = lock(&lane.state);
        if state.closed {
            return Err(ErrorCode::EngineFailed);
        }
        if state.busy {
            let limit = usize::try_from(self.limits.waiting).unwrap_or(usize::MAX);
            let full = limit > 0 && state.waiting.len() >= limit;
            // A warm-up never waits, and only so many jobs may.
            if full || matches!(task, Task::Warm(_)) {
                return Err(ErrorCode::QueueFull);
            }
        }
        let ticket = Ticket::new(events);
        let work = Work {
            ticket: Arc::clone(&ticket),
            task,
            since: Instant::now(),
        };
        if state.busy {
            state.waiting.push_back(Waiting { work, told: 0 });
            state.tell_places();
        } else {
            state.busy = true;
            state.next = Some(work);
            lane.wake.notify_one();
        }
        drop(state);
        let lane = Arc::clone(lane);
        Ok(TakenJob::new(move || {
            ticket.cancel();
            lane.leave(&ticket);
        }))
    }

    /// The forwarder, if the server hands jobs on to `provider`.
    fn forwarder_to(&self, provider: &str) -> Option<&Arc<dyn Forwarder>> {
        self.forwarding
            .as_ref()
            .filter(|forwarding| forwarding.providers.iter().any(|id| id == provider))
            .map(|forwarding| &forwarding.forwarder)
    }

    /// Hands `job` on to `provider`, on a thread of its own: the provider
    /// computes, so the job waits for nothing here.
    fn hand_on(
        &self,
        provider: &str,
        model: &str,
        api_key: &Secret,
        job: Job,
        events: JobEvents,
    ) -> Result<TakenJob, ErrorCode> {
        let Some(forwarder) = self.forwarder_to(provider) else {
            return Err(ErrorCode::NotForwarded);
        };
        // A job for OpenRouter says the way its request takes there (the
        // data policy with credit, the free models to fall back on). One
        // that says none comes from an app that didn't know of the way and
        // may have left out a sign-in for credit: it is not handed on, so
        // that no dictation reaches a provider its speaker ruled out.
        if !job.says_its_way_to(provider) {
            // For whoever runs the server: the provider is one it hands on
            // to, and the refusal would look like a mistake without this.
            warn!(
                "A job for {provider} doesn't say the way its request takes there (an app of an older build?): it is not handed on"
            );
            return Err(ErrorCode::NotForwarded);
        }
        let forwarder = Arc::clone(forwarder);
        let ticket = Ticket::new(events);
        let handed_on = Arc::clone(&ticket);
        let (provider, model, api_key) = (provider.to_string(), model.to_string(), api_key.clone());
        let since = Instant::now();
        let spawned = thread::Builder::new()
            .name("llm-forward".to_string())
            .spawn(move || {
                let waited_ms = millis(since.elapsed());
                let began = Instant::now();
                if handed_on.is_cancelled() {
                    return;
                }
                let ran = catch_unwind(AssertUnwindSafe(|| {
                    forwarder
                        .run(&provider, &model, &api_key, &job, &handed_on.cancelled)
                        .map(Some)
                }));
                if ran.is_err() {
                    warn!(
                        "A job handed on to {provider}: the forwarder panicked, and the job fails"
                    );
                }
                handed_on.answer(last_event(ran, waited_ms, millis(began.elapsed())));
            });
        if let Err(error) = spawned {
            warn!("A job to hand on got no thread ({error})");
            return Err(ErrorCode::EngineFailed);
        }
        Ok(TakenJob::new(move || ticket.cancel()))
    }
}

impl PostProcessing for PostProcessQueue {
    fn offer(&self) -> PostProcessOffer {
        PostProcessOffer {
            models: self
                .lanes
                .iter()
                .map(|(id, _)| OfferedLlm { id: id.clone() })
                .collect(),
            forwards: self
                .forwarding
                .as_ref()
                .map(|forwarding| forwarding.providers.clone())
                .unwrap_or_default(),
            queue: self.limits.waiting,
            request_bytes: self.limits.request_bytes,
            // What a job may require of it, so that the app asks it nothing
            // it would refuse after it got the text.
            knows: PostProcessOffer::known_requirements(),
        }
    }

    fn run(&self, model: &JobModel, job: Job, events: JobEvents) -> Result<TakenJob, ErrorCode> {
        match model {
            JobModel::Own { id } => self.queue(id, Task::Run(job), events),
            JobModel::Forwarded {
                provider,
                model,
                api_key,
            } => self.hand_on(provider, model, api_key, job, events),
        }
    }

    fn warm(
        &self,
        model: &JobModel,
        job: Job,
        mut events: JobEvents,
    ) -> Result<TakenJob, ErrorCode> {
        match model {
            JobModel::Own { id } => self.queue(id, Task::Warm(job), events),
            JobModel::Forwarded { provider, .. } => {
                if self.forwarder_to(provider).is_none() {
                    return Err(ErrorCode::NotForwarded);
                }
                // Nothing of a provider's is held here that could read
                // ahead: the warm-up is over as it comes.
                deliver(&mut events, JobEvent::Warmed { ms: 0 });
                Ok(TakenJob::settled())
            }
        }
    }
}

impl Drop for PostProcessQueue {
    fn drop(&mut self) {
        for (_, lane) in &self.lanes {
            lock(&lane.state).closed = true;
            lane.wake.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};

    use danywhere_core::openrouter_way::OpenRouterWay;
    use danywhere_core::post_process_job::{JobFailure, JobPrompt, JobRequest};
    use danywhere_core::server_protocol::{ClientMessage, Limits, ServerMessage, OPENROUTER_WAY};

    use crate::pool::Pool;
    use crate::session::{Outbox, Session, SessionConfig};

    const GEMMA: &str = "gemma-4-12b";
    const OTHER: &str = "qwen-3.5-9b";
    /// How long a test waits for another thread before it gives up.
    const WAIT: Duration = Duration::from_secs(5);
    /// How long a test waits for what must not come.
    const BRIEF: Duration = Duration::from_millis(50);
    /// How long a job is kept under way where its time is looked at.
    const PAUSE: Duration = Duration::from_millis(30);
    /// What a fake says a job waited and took: the queue says otherwise.
    const MADE_UP_MS: u64 = 99_999;

    /// A call of a fake, as it began.
    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        Run(Job),
        Warm(Job),
        Forward {
            provider: String,
            model: String,
            key: String,
            job: Job,
        },
    }

    /// What a fake's call gives once the test lets it end.
    enum Reply {
        Done(&'static str),
        Fail(JobFailure, Option<u16>),
        Panic,
    }

    /// A model of the server's own and a forwarder in one: each call tells
    /// the test that it began and waits until the test answers it, one
    /// answer per call. A call that waits is a job under way.
    struct Fake {
        began: mpsc::Sender<Call>,
        answers: Mutex<mpsc::Receiver<Reply>>,
        /// Whether each call found itself cancelled when it was answered.
        stopped: Mutex<Vec<bool>>,
        running: AtomicUsize,
        most_at_once: AtomicUsize,
    }

    /// A fake, what tells that a call began, and what answers a call.
    fn fake() -> (Arc<Fake>, mpsc::Receiver<Call>, mpsc::Sender<Reply>) {
        let (began, begun) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        let fake = Arc::new(Fake {
            began,
            answers: Mutex::new(answers),
            stopped: Mutex::new(Vec::new()),
            running: AtomicUsize::new(0),
            most_at_once: AtomicUsize::new(0),
        });
        (fake, begun, answer)
    }

    impl Fake {
        /// A call under way: tells the test, then waits for its answer.
        fn call(&self, call: Call, cancelled: &AtomicBool) -> Result<&'static str, JobError> {
            let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.most_at_once.fetch_max(running, Ordering::SeqCst);
            let _ = self.began.send(call);
            // Calls at once take their answers in turn.
            let reply = self.answers.lock().unwrap().recv_timeout(WAIT);
            self.stopped
                .lock()
                .unwrap()
                .push(cancelled.load(Ordering::SeqCst));
            self.running.fetch_sub(1, Ordering::SeqCst);
            match reply {
                Ok(Reply::Done(text)) => Ok(text),
                Ok(Reply::Fail(reason, status)) => Err(JobError::new(reason, status)),
                Ok(Reply::Panic) => panic!("the fake breaks, as its test asked"),
                // A test that has ended answers nothing more, and lets go.
                Err(_) => Err(JobError::new(JobFailure::Timeout, None)),
            }
        }

        fn stopped(&self) -> Vec<bool> {
            self.stopped.lock().unwrap().clone()
        }
    }

    /// Waits until `holds` does.
    fn until(what: &str, holds: impl Fn() -> bool) {
        let began = Instant::now();
        while !holds() {
            assert!(began.elapsed() < WAIT, "waited in vain for: {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// What a fake gives for a job that went well.
    fn done(text: &str) -> JobDone {
        JobDone {
            text: text.to_string(),
            request: JobRequest {
                system: Some("Correct the punctuation.".to_string()),
                user: "<transcript>…</transcript>".to_string(),
            },
            prompt: "Correct the punctuation.".to_string(),
            effort_refused: false,
            waited_ms: MADE_UP_MS,
            ms: MADE_UP_MS,
        }
    }

    impl OwnModel for Fake {
        fn run(&self, job: &Job, cancelled: &AtomicBool) -> Result<JobDone, JobError> {
            self.call(Call::Run(job.clone()), cancelled).map(done)
        }

        fn warm(&self, job: &Job, cancelled: &AtomicBool) -> Result<(), JobError> {
            self.call(Call::Warm(job.clone()), cancelled).map(|_| ())
        }
    }

    impl Forwarder for Fake {
        fn run(
            &self,
            provider: &str,
            model: &str,
            api_key: &Secret,
            job: &Job,
            cancelled: &AtomicBool,
        ) -> Result<JobDone, JobError> {
            let call = Call::Forward {
                provider: provider.to_string(),
                model: model.to_string(),
                key: api_key.expose().to_string(),
                job: job.clone(),
            };
            self.call(call, cancelled).map(done)
        }
    }

    fn job(text: &str) -> Job {
        Job {
            text: text.to_string(),
            ..Job::default()
        }
    }

    /// A job as a warm-up carries it: no text yet.
    fn ahead() -> Job {
        Job {
            prompts: vec![JobPrompt {
                name: "Clean Up".to_string(),
                text: "Correct the punctuation.".to_string(),
            }],
            ..Job::default()
        }
    }

    fn own(id: &str) -> JobModel {
        JobModel::Own { id: id.to_string() }
    }

    fn at(provider: &str) -> JobModel {
        JobModel::Forwarded {
            provider: provider.to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        }
    }

    fn llm(id: &str, model: &Arc<Fake>) -> OwnLlm {
        OwnLlm {
            id: id.to_string(),
            model: Arc::clone(model) as Arc<dyn OwnModel>,
        }
    }

    fn forwarding(forwarder: &Arc<Fake>, providers: &[&str]) -> Option<Forwarding> {
        Some(Forwarding {
            forwarder: Arc::clone(forwarder) as Arc<dyn Forwarder>,
            providers: providers.iter().map(|id| id.to_string()).collect(),
        })
    }

    fn may_wait(waiting: u32) -> QueueLimits {
        QueueLimits {
            waiting,
            request_bytes: 0,
        }
    }

    /// A queue of the one model [`GEMMA`], of which so many jobs may wait.
    fn queue_of(model: &Arc<Fake>, waiting: u32) -> PostProcessQueue {
        PostProcessQueue::new(vec![llm(GEMMA, model)], None, may_wait(waiting))
    }

    /// A sink, and what it is told.
    fn sink() -> (JobEvents, mpsc::Receiver<JobEvent>) {
        let (sender, told) = mpsc::channel();
        let events: JobEvents = Box::new(move |event| {
            let _ = sender.send(event);
        });
        (events, told)
    }

    /// A sink the test holds back: whoever lets go of it waits there until
    /// the test says so, as a busy computer keeps a thread waiting. The
    /// sink, what it is told, and what lets it go.
    fn held_sink() -> (JobEvents, mpsc::Receiver<JobEvent>, mpsc::Sender<()>) {
        /// Its sender goes only after the wait in `drop`.
        struct Held {
            sender: mpsc::Sender<JobEvent>,
            let_go: mpsc::Receiver<()>,
        }
        impl Drop for Held {
            fn drop(&mut self) {
                let _ = self.let_go.recv_timeout(WAIT);
            }
        }
        let (sender, told) = mpsc::channel();
        let (let_go, held) = mpsc::channel();
        let held = Held {
            sender,
            let_go: held,
        };
        let events: JobEvents = Box::new(move |event| {
            // The whole of it, so that it goes when the sink does.
            let held = &held;
            let _ = held.sender.send(event);
        });
        (events, told, let_go)
    }

    /// Hands a job with `text` in for `model`: what cancels it, and what it
    /// is told.
    fn hand_in(
        queue: &PostProcessQueue,
        model: &JobModel,
        text: &str,
    ) -> (TakenJob, mpsc::Receiver<JobEvent>) {
        let (events, told) = sink();
        let taken = queue
            .run(model, job(text), events)
            .expect("the job is taken");
        (taken, told)
    }

    /// The next event, waited for, with its times as the queue measured
    /// them.
    fn next_timed(told: &mpsc::Receiver<JobEvent>) -> Option<JobEvent> {
        told.recv_timeout(WAIT).ok()
    }

    /// The next event, waited for. Its times are the clock's, so they are
    /// set to nothing here.
    fn next(told: &mpsc::Receiver<JobEvent>) -> Option<JobEvent> {
        next_timed(told).map(|event| match event {
            JobEvent::Done(done) => JobEvent::Done(JobDone {
                waited_ms: 0,
                ms: 0,
                ..done
            }),
            JobEvent::Warmed { .. } => JobEvent::Warmed { ms: 0 },
            JobEvent::Failed(failed) => JobEvent::Failed(JobFailed {
                waited_ms: 0,
                ms: 0,
                ..failed
            }),
            queued @ JobEvent::Queued(_) => queued,
        })
    }

    /// Waits until a job that has had its last event has lost its sink, and
    /// nothing more was said to it. That takes a moment: what tells the
    /// last event lets go of the sink after it, on a thread of the queue.
    /// Only a sink that is dropped before a call returns (a job refused or
    /// cancelled) is gone at once.
    fn gone(told: &mpsc::Receiver<JobEvent>) {
        assert_eq!(told.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    }

    /// The last event of a job that gave `text`, as [`next`] reads it.
    fn finished(text: &str) -> Option<JobEvent> {
        Some(JobEvent::Done(JobDone {
            waited_ms: 0,
            ms: 0,
            ..done(text)
        }))
    }

    /// The last event of a job that gave nothing, as [`next`] reads it.
    fn failed(
        code: ErrorCode,
        reason: Option<JobFailure>,
        status: Option<u16>,
    ) -> Option<JobEvent> {
        Some(JobEvent::Failed(JobFailed {
            code,
            reason,
            status,
            answer: None,
            waited_ms: 0,
            ms: 0,
        }))
    }

    /// The next call of a fake that began, waited for.
    fn begins(begun: &mpsc::Receiver<Call>) -> Option<Call> {
        begun.recv_timeout(WAIT).ok()
    }

    fn runs(text: &str) -> Option<Call> {
        Some(Call::Run(job(text)))
    }

    #[test]
    fn two_jobs_for_one_model_run_one_after_the_other_and_the_second_is_told_its_place_once() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        // Handing the second in waits for nothing: the first is under way.
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));
        // It waits for the first one's end, and is told nothing more.
        assert!(begun.recv_timeout(BRIEF).is_err());
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
        // A job that runs at once is told nothing before its end.
        assert_eq!(first.try_recv(), Err(TryRecvError::Empty));

        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
        assert_eq!(begins(&begun), runs("zwei"));
        // Nothing tells a job that its turn has come.
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(model.most_at_once.load(Ordering::SeqCst), 1);
        assert_eq!(model.stopped(), vec![false, false]);
    }

    #[test]
    fn three_jobs_are_told_their_places_and_move_up_when_the_one_under_way_has_ended() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        let (_three, third) = hand_in(&queue, &gemma, "drei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));
        assert_eq!(next(&third), Some(JobEvent::Queued(2)));

        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
        assert_eq!(begins(&begun), runs("zwei"));
        // The second runs now and is told nothing; the third has one
        // before it.
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(next(&third), Some(JobEvent::Queued(1)));
        assert_eq!(third.try_recv(), Err(TryRecvError::Empty));

        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(begins(&begun), runs("drei"));
        assert_eq!(third.try_recv(), Err(TryRecvError::Empty));
        answer.send(Reply::Done("Drei.")).expect("the model waits");
        assert_eq!(next(&third), finished("Drei."));
        assert_eq!(model.most_at_once.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_full_queue_refuses_the_next_job_until_one_of_them_has_ended() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 1);
        let gemma = own(GEMMA);

        // The limit counts the jobs that wait, not the one under way.
        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));

        let (events, third) = sink();
        assert_eq!(
            queue.run(&gemma, job("drei"), events).err(),
            Some(ErrorCode::QueueFull)
        );
        // What was refused is told nothing: its sink is gone.
        assert_eq!(third.try_recv(), Err(TryRecvError::Disconnected));

        // Once the first has ended, none waits, and there is room again.
        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
        let (_four, fourth) = hand_in(&queue, &gemma, "vier");
        assert_eq!(next(&fourth), Some(JobEvent::Queued(1)));
        let (events, _fifth) = sink();
        assert_eq!(
            queue.run(&gemma, job("fünf"), events).err(),
            Some(ErrorCode::QueueFull)
        );

        assert_eq!(begins(&begun), runs("zwei"));
        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(begins(&begun), runs("vier"));
        answer.send(Reply::Done("Vier.")).expect("the model waits");
        assert_eq!(next(&fourth), finished("Vier."));
        // The refused ones never reached the model.
        assert!(begun.recv_timeout(BRIEF).is_err());
    }

    #[test]
    fn without_a_limit_any_number_of_jobs_may_wait() {
        let (model, begun, _answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);
        let (_one, _first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let mut kept = Vec::new();
        for place in 1..=12 {
            let (taken, told) = hand_in(&queue, &gemma, "noch einer");
            assert_eq!(next(&told), Some(JobEvent::Queued(place)));
            kept.push((taken, told));
        }
    }

    #[test]
    fn a_waiting_job_that_is_cancelled_leaves_the_queue_and_those_behind_it_move_up() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (two, second) = hand_in(&queue, &gemma, "zwei");
        let (_three, third) = hand_in(&queue, &gemma, "drei");
        let (_four, fourth) = hand_in(&queue, &gemma, "vier");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));
        assert_eq!(next(&third), Some(JobEvent::Queued(2)));
        assert_eq!(next(&fourth), Some(JobEvent::Queued(3)));

        two.cancel();
        assert_eq!(next(&third), Some(JobEvent::Queued(1)));
        assert_eq!(next(&fourth), Some(JobEvent::Queued(2)));
        // Nothing more is said of the cancelled one: its sink is gone.
        assert_eq!(second.try_recv(), Err(TryRecvError::Disconnected));
        // Cancelling it again is nothing.
        two.cancel();
        assert_eq!(third.try_recv(), Err(TryRecvError::Empty));

        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
        // The model never sees the cancelled job.
        assert_eq!(begins(&begun), runs("drei"));
        assert_eq!(next(&fourth), Some(JobEvent::Queued(1)));
        answer.send(Reply::Done("Drei.")).expect("the model waits");
        assert_eq!(next(&third), finished("Drei."));
        assert_eq!(begins(&begun), runs("vier"));
        answer.send(Reply::Done("Vier.")).expect("the model waits");
        assert_eq!(next(&fourth), finished("Vier."));
        assert_eq!(model.stopped(), vec![false, false, false]);
    }

    #[test]
    fn a_job_under_way_that_is_cancelled_is_told_to_stop_and_what_it_gives_goes_nowhere() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));

        one.cancel();
        // From here nothing is said of it, whatever its model still gives.
        assert_eq!(first.try_recv(), Err(TryRecvError::Disconnected));
        answer.send(Reply::Done("Eins.")).expect("the model waits");
        // The queue goes on with the next one.
        assert_eq!(begins(&begun), runs("zwei"));
        // The model saw the cancel while the job was under way.
        assert_eq!(model.stopped(), vec![true]);
        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(model.stopped(), vec![true, false]);
        // A cancel of what has ended is nothing.
        one.cancel();
    }

    #[test]
    fn two_models_do_not_wait_for_each_other() {
        let (gemma_model, gemma_begun, gemma_answer) = fake();
        let (other_model, other_begun, other_answer) = fake();
        let queue = PostProcessQueue::new(
            vec![llm(GEMMA, &gemma_model), llm(OTHER, &other_model)],
            None,
            may_wait(1),
        );

        let (_one, first) = hand_in(&queue, &own(GEMMA), "eins");
        let (_two, second) = hand_in(&queue, &own(OTHER), "zwei");
        // Both are under way, and neither has ended.
        assert_eq!(begins(&gemma_begun), runs("eins"));
        assert_eq!(begins(&other_begun), runs("zwei"));
        // The second model answers while the first still runs, and its job
        // never waited.
        other_answer
            .send(Reply::Done("Zwei."))
            .expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(first.try_recv(), Err(TryRecvError::Empty));
        gemma_answer
            .send(Reply::Done("Eins."))
            .expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
    }

    #[test]
    fn a_warm_up_runs_on_a_free_model_and_is_refused_by_a_busy_one() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (events, warmed) = sink();
        let _warm = queue
            .warm(&gemma, ahead(), events)
            .expect("the model is free");
        assert_eq!(begins(&begun), Some(Call::Warm(ahead())));
        // While it runs the model is busy: a second warm-up is refused, and
        // a job waits behind the first.
        let (events, refused) = sink();
        assert_eq!(
            queue.warm(&gemma, ahead(), events).err(),
            Some(ErrorCode::QueueFull)
        );
        assert_eq!(refused.try_recv(), Err(TryRecvError::Disconnected));
        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(next(&first), Some(JobEvent::Queued(1)));

        answer.send(Reply::Done("")).expect("the model waits");
        assert_eq!(next(&warmed), Some(JobEvent::Warmed { ms: 0 }));
        assert_eq!(begins(&begun), runs("eins"));
        // A job under way keeps a warm-up out too.
        let (events, _refused) = sink();
        assert_eq!(
            queue.warm(&gemma, ahead(), events).err(),
            Some(ErrorCode::QueueFull)
        );
        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));

        // The model is free again.
        let (events, warmed) = sink();
        let _warm = queue
            .warm(&gemma, ahead(), events)
            .expect("the model is free");
        assert_eq!(begins(&begun), Some(Call::Warm(ahead())));
        answer.send(Reply::Done("")).expect("the model waits");
        assert_eq!(next(&warmed), Some(JobEvent::Warmed { ms: 0 }));
    }

    #[test]
    fn a_job_or_a_warm_up_that_ran_and_failed_says_why() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        answer
            .send(Reply::Fail(JobFailure::Status, Some(503)))
            .expect("the model waits");
        assert_eq!(
            next(&first),
            failed(
                ErrorCode::PostProcessFailed,
                Some(JobFailure::Status),
                Some(503)
            )
        );

        let (events, warmed) = sink();
        let _warm = queue
            .warm(&gemma, ahead(), events)
            .expect("the model is free");
        assert_eq!(begins(&begun), Some(Call::Warm(ahead())));
        answer
            .send(Reply::Fail(JobFailure::Unavailable, None))
            .expect("the model waits");
        assert_eq!(
            next(&warmed),
            failed(
                ErrorCode::PostProcessFailed,
                Some(JobFailure::Unavailable),
                None
            )
        );
    }

    #[test]
    fn a_model_that_panics_fails_its_job_and_the_queue_goes_on() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));

        answer.send(Reply::Panic).expect("the model waits");
        assert_eq!(next(&first), failed(ErrorCode::EngineFailed, None, None));
        // The one that waited runs, and so does one that comes after.
        assert_eq!(begins(&begun), runs("zwei"));
        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(next(&second), finished("Zwei."));
        let (_three, third) = hand_in(&queue, &gemma, "drei");
        assert_eq!(begins(&begun), runs("drei"));
        answer.send(Reply::Done("Drei.")).expect("the model waits");
        assert_eq!(next(&third), finished("Drei."));
        gone(&third);
    }

    #[test]
    fn a_sink_that_panics_takes_neither_its_model_nor_the_queue_with_it() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        // A job whose sink breaks at the first thing it is told.
        let broken: JobEvents = Box::new(|_| panic!("the sink breaks, as its test asked"));
        let _two = queue
            .run(&gemma, job("zwei"), broken)
            .expect("the job is taken");
        let (_three, third) = hand_in(&queue, &gemma, "drei");
        assert_eq!(next(&third), Some(JobEvent::Queued(2)));

        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(next(&first), finished("Eins."));
        assert_eq!(begins(&begun), runs("zwei"));
        assert_eq!(next(&third), Some(JobEvent::Queued(1)));
        answer.send(Reply::Done("Zwei.")).expect("the model waits");
        assert_eq!(begins(&begun), runs("drei"));
        answer.send(Reply::Done("Drei.")).expect("the model waits");
        assert_eq!(next(&third), finished("Drei."));
    }

    // What tells a job its last event lets go of the job's sink after it,
    // on a thread of the queue. Whoever has just heard the last event may
    // find the sink still there, so a test that looks for the sink's end
    // waits for it ([`gone`]): one that expected it at once failed whenever
    // its computer kept the queue's thread waiting in between.
    #[test]
    fn a_jobs_sink_is_let_go_after_its_last_event_not_with_it() {
        let (model, begun, answer) = fake();
        let (forwarder, forwarded, forward) = fake();
        let queue = PostProcessQueue::new(
            vec![llm(GEMMA, &model)],
            forwarding(&forwarder, &["anthropic"]),
            may_wait(0),
        );
        // A model of the server's own, then a provider.
        for (model, begun, answer) in [
            (own(GEMMA), &begun, &answer),
            (at("anthropic"), &forwarded, &forward),
        ] {
            let (events, told, let_go) = held_sink();
            let _taken = queue
                .run(&model, job("eins"), events)
                .expect("the job is taken");
            assert!(begins(begun).is_some());
            answer.send(Reply::Done("Eins.")).expect("the call waits");
            assert_eq!(next(&told), finished("Eins."));
            // The job has had its last event, and its sink is still there.
            assert_eq!(told.try_recv(), Err(TryRecvError::Empty));
            let_go.send(()).expect("the sink waits to be let go");
            gone(&told);
        }
    }

    #[test]
    fn a_job_for_a_provider_is_handed_on_with_its_model_and_its_key() {
        let (model, model_begun, _model_answer) = fake();
        let (forwarder, begun, answer) = fake();
        let queue = PostProcessQueue::new(
            vec![llm(GEMMA, &model)],
            forwarding(&forwarder, &["anthropic", "openai"]),
            may_wait(0),
        );

        let (_one, first) = hand_in(&queue, &at("anthropic"), "eins");
        assert_eq!(
            begins(&begun),
            Some(Call::Forward {
                provider: "anthropic".to_string(),
                model: "claude-haiku-5-5".to_string(),
                key: "sk-ant-secret".to_string(),
                job: job("eins"),
            })
        );
        // It waits for no queue, so it is told nothing before its end.
        assert_eq!(first.try_recv(), Err(TryRecvError::Empty));
        answer
            .send(Reply::Done("Eins."))
            .expect("the forwarder waits");
        assert_eq!(next(&first), finished("Eins."));
        gone(&first);
        // None of it went to a model of the server's own.
        assert!(model_begun.try_recv().is_err());

        // One that fails at its provider says why, with the status.
        let (_two, second) = hand_in(&queue, &at("openai"), "zwei");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        answer
            .send(Reply::Fail(JobFailure::KeyRefused, None))
            .expect("the forwarder waits");
        assert_eq!(
            next(&second),
            failed(
                ErrorCode::PostProcessFailed,
                Some(JobFailure::KeyRefused),
                None
            )
        );
    }

    #[test]
    fn jobs_for_providers_run_side_by_side_whatever_waits_for_a_model() {
        let (model, model_begun, _model_answer) = fake();
        let (forwarder, begun, answer) = fake();
        let queue = PostProcessQueue::new(
            vec![llm(GEMMA, &model)],
            forwarding(&forwarder, &["anthropic"]),
            may_wait(1),
        );
        // The model's queue is full.
        let (_one, _first) = hand_in(&queue, &own(GEMMA), "eins");
        assert_eq!(begins(&model_begun), runs("eins"));
        let (_two, _second) = hand_in(&queue, &own(GEMMA), "zwei");
        let (events, _refused) = sink();
        assert_eq!(
            queue.run(&own(GEMMA), job("drei"), events).err(),
            Some(ErrorCode::QueueFull)
        );

        let handed_on: Vec<_> = (0..3)
            .map(|_| hand_in(&queue, &at("anthropic"), "weiter"))
            .collect();
        // All three are under way before any of them has ended.
        for _ in 0..3 {
            assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        }
        for _ in 0..3 {
            answer.send(Reply::Done("Weiter.")).expect("a call waits");
        }
        for (_, told) in &handed_on {
            // None of them was told a place.
            assert_eq!(next(told), finished("Weiter."));
        }
    }

    #[test]
    fn a_job_is_handed_on_only_to_a_provider_the_server_allows() {
        let (model, model_begun, _model_answer) = fake();
        let (forwarder, begun, _answer) = fake();
        let allows_one = PostProcessQueue::new(
            vec![llm(GEMMA, &model)],
            forwarding(&forwarder, &["anthropic"]),
            may_wait(0),
        );
        let allows_none = queue_of(&model, 0);
        let refused = |queue: &PostProcessQueue, model: &JobModel, warm: bool| {
            let (events, told) = sink();
            let code = if warm {
                queue.warm(model, ahead(), events).err()
            } else {
                queue.run(model, job("eins"), events).err()
            };
            // What was refused is told nothing.
            assert_eq!(told.try_recv(), Err(TryRecvError::Disconnected));
            code
        };
        for warm in [false, true] {
            // A provider the server doesn't hand on to.
            assert_eq!(
                refused(&allows_one, &at("openrouter"), warm),
                Some(ErrorCode::NotForwarded)
            );
            // A server that hands nothing on.
            assert_eq!(
                refused(&allows_none, &at("anthropic"), warm),
                Some(ErrorCode::NotForwarded)
            );
            // A model of its own the server doesn't hold: never another one.
            assert_eq!(
                refused(&allows_one, &own("gemma-4-27b"), warm),
                Some(ErrorCode::UnknownModel)
            );
            // A provider's id is no model of the server's own, nor the
            // other way round.
            assert_eq!(
                refused(&allows_one, &own("anthropic"), warm),
                Some(ErrorCode::UnknownModel)
            );
            assert_eq!(
                refused(&allows_one, &at(GEMMA), warm),
                Some(ErrorCode::NotForwarded)
            );
        }
        // None of it reached the forwarder or the model.
        assert!(begun.recv_timeout(BRIEF).is_err());
        assert!(model_begun.try_recv().is_err());
    }

    #[test]
    fn a_cancelled_job_at_a_provider_is_told_to_stop_and_what_it_gives_goes_nowhere() {
        let (forwarder, begun, answer) = fake();
        let queue = PostProcessQueue::new(
            Vec::new(),
            forwarding(&forwarder, &["anthropic"]),
            may_wait(0),
        );
        let (one, first) = hand_in(&queue, &at("anthropic"), "eins");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        one.cancel();
        // From here nothing is said of it, whatever its provider still
        // gives: its sink is gone.
        assert_eq!(first.try_recv(), Err(TryRecvError::Disconnected));
        answer
            .send(Reply::Done("Eins."))
            .expect("the forwarder waits");
        until("the cancelled call's end", || {
            forwarder.stopped().len() == 1
        });
        // The forwarder saw the cancel while the job was under way.
        assert_eq!(forwarder.stopped(), vec![true]);
        // The next job is none the worse for it.
        let (_two, second) = hand_in(&queue, &at("anthropic"), "zwei");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        answer
            .send(Reply::Done("Zwei."))
            .expect("the forwarder waits");
        assert_eq!(next(&second), finished("Zwei."));
        assert_eq!(forwarder.stopped(), vec![true, false]);
        // A cancel of what has ended is nothing.
        one.cancel();
    }

    #[test]
    fn a_forwarder_that_panics_fails_its_job_alone() {
        let (forwarder, begun, answer) = fake();
        let queue = PostProcessQueue::new(
            Vec::new(),
            forwarding(&forwarder, &["anthropic"]),
            may_wait(0),
        );
        let (_one, first) = hand_in(&queue, &at("anthropic"), "eins");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        answer.send(Reply::Panic).expect("the forwarder waits");
        assert_eq!(next(&first), failed(ErrorCode::EngineFailed, None, None));
        let (_two, second) = hand_in(&queue, &at("anthropic"), "zwei");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        answer
            .send(Reply::Done("Zwei."))
            .expect("the forwarder waits");
        assert_eq!(next(&second), finished("Zwei."));
    }

    #[test]
    fn a_warm_up_for_a_provider_is_answered_at_once_and_reaches_no_one() {
        let (forwarder, begun, _answer) = fake();
        let queue = PostProcessQueue::new(
            Vec::new(),
            forwarding(&forwarder, &["anthropic"]),
            may_wait(0),
        );
        let (events, warmed) = sink();
        let warm = queue
            .warm(&at("anthropic"), ahead(), events)
            .expect("a provider the server hands on to");
        // Nothing of a provider's is held here that could read ahead.
        assert_eq!(warmed.try_recv(), Ok(JobEvent::Warmed { ms: 0 }));
        assert_eq!(warmed.try_recv(), Err(TryRecvError::Disconnected));
        assert!(begun.recv_timeout(BRIEF).is_err());
        warm.cancel();
    }

    #[test]
    fn the_queue_says_how_long_a_job_waited_and_ran_whatever_its_model_says() {
        let (model, begun, answer) = fake();
        let queue = queue_of(&model, 0);
        let gemma = own(GEMMA);
        let pause = u64::try_from(PAUSE.as_millis()).expect("a short pause");

        let (_one, first) = hand_in(&queue, &gemma, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        let (_two, second) = hand_in(&queue, &gemma, "zwei");
        assert_eq!(next(&second), Some(JobEvent::Queued(1)));
        // The first runs for at least this long, and the second waits
        // for it.
        thread::sleep(PAUSE);
        answer.send(Reply::Done("Eins.")).expect("the model waits");
        let Some(JobEvent::Done(first)) = next_timed(&first) else {
            panic!("the first job isn't done");
        };
        assert!(
            (pause..MADE_UP_MS).contains(&first.ms),
            "ran for {} ms",
            first.ms
        );
        // It ran at once: whatever it waited, it is not what its model
        // made up.
        assert!(
            first.waited_ms < MADE_UP_MS,
            "waited {} ms",
            first.waited_ms
        );

        assert_eq!(begins(&begun), runs("zwei"));
        thread::sleep(PAUSE);
        answer
            .send(Reply::Fail(JobFailure::Timeout, None))
            .expect("the model waits");
        // A job that failed says how long it waited and ran, too.
        let Some(JobEvent::Failed(second)) = next_timed(&second) else {
            panic!("the second job didn't fail");
        };
        assert_eq!(second.reason, Some(JobFailure::Timeout));
        assert!(
            (pause..MADE_UP_MS).contains(&second.waited_ms),
            "waited {} ms",
            second.waited_ms
        );
        assert!(
            (pause..MADE_UP_MS).contains(&second.ms),
            "ran for {} ms",
            second.ms
        );
    }

    #[test]
    fn the_offer_names_the_models_the_providers_and_the_limits() {
        let (model, _begun, _answer) = fake();
        let (forwarder, _forwarded, _forward) = fake();
        let queue = PostProcessQueue::new(
            vec![llm(GEMMA, &model), llm(OTHER, &model)],
            forwarding(&forwarder, &["anthropic", "openai"]),
            QueueLimits {
                waiting: 8,
                request_bytes: 262_144,
            },
        );
        let offer = queue.offer();
        assert_eq!(
            offer,
            PostProcessOffer {
                models: vec![
                    OfferedLlm {
                        id: GEMMA.to_string()
                    },
                    OfferedLlm {
                        id: OTHER.to_string()
                    },
                ],
                forwards: vec!["anthropic".to_string(), "openai".to_string()],
                queue: 8,
                request_bytes: 262_144,
                knows: PostProcessOffer::known_requirements(),
            }
        );
        // It says that it knows the word lists' check, so that the app asks
        // it that.
        assert!(offer.knows(danywhere_core::server_protocol::NAME_CHECK));
        // The offer takes what the queue takes.
        assert!(offer.takes(&own(GEMMA)) && offer.takes(&at("openai")));
        assert!(!offer.takes(&own("anthropic")) && !offer.takes(&at("openrouter")));

        // A queue of nothing offers nothing.
        let nothing = PostProcessQueue::new(Vec::new(), None, QueueLimits::default());
        assert!(nothing.offer().is_empty());
        // One that only hands on offers its providers.
        let hands_on =
            PostProcessQueue::new(Vec::new(), forwarding(&forwarder, &["openai"]), may_wait(0));
        assert_eq!(
            hands_on.offer(),
            PostProcessOffer {
                forwards: vec!["openai".to_string()],
                knows: PostProcessOffer::known_requirements(),
                ..PostProcessOffer::default()
            }
        );
    }

    #[test]
    fn a_session_is_told_its_jobs_places_and_gets_their_texts_through_the_queue() {
        let (model, begun, answer) = fake();
        let queue = Arc::new(queue_of(&model, 0));
        let (sender, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let now = Instant::now();
        let mut session = Session::new(
            Arc::new(Pool::new(Vec::new(), Vec::new())),
            queue.clone(),
            SessionConfig {
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                limits: Limits::default(),
                max_operations: 4,
                post_process_request_bytes: 0,
                label: "queue".to_string(),
            },
            Outbox::new(sender),
            now,
        );
        let mut say = |id: u32, text: &str| {
            let message = ClientMessage::PostProcess {
                id,
                model: own(GEMMA),
                requires: Vec::new(),
                job: job(text),
            };
            session.on_text(&message.to_json(), now);
        };
        say(1, "eins");
        assert_eq!(begins(&begun), runs("eins"));
        say(2, "zwei");
        say(3, "drei");
        // The second is cancelled while it waits: the third moves up, and
        // the model never sees the second.
        session.on_text(&ClientMessage::Cancel { id: 2 }.to_json(), now);
        answer.send(Reply::Done("Eins.")).expect("the model waits");
        assert_eq!(begins(&begun), runs("drei"));
        answer.send(Reply::Done("Drei.")).expect("the model waits");

        // Six messages: the last one comes from the model's thread.
        let mut said = Vec::new();
        let waiting = Instant::now();
        while said.len() < 6 && waiting.elapsed() < WAIT {
            match sent.try_recv() {
                // The times in a result are the clock's.
                Ok(ServerMessage::PostProcessDone { id, result }) => {
                    said.push(ServerMessage::PostProcessDone {
                        id,
                        result: JobDone {
                            waited_ms: 0,
                            ms: 0,
                            ..result
                        },
                    });
                }
                Ok(message) => said.push(message),
                Err(_) => thread::sleep(Duration::from_millis(2)),
            }
        }
        let text_of = |id, text| ServerMessage::PostProcessDone {
            id,
            result: JobDone {
                waited_ms: 0,
                ms: 0,
                ..done(text)
            },
        };
        assert!(
            matches!(
                said.first(),
                Some(ServerMessage::Hello { post_process, .. }) if *post_process == queue.offer()
            ),
            "{said:?}"
        );
        assert_eq!(
            said[1..],
            [
                ServerMessage::PostProcessQueued { id: 2, position: 1 },
                ServerMessage::PostProcessQueued { id: 3, position: 2 },
                ServerMessage::PostProcessQueued { id: 3, position: 1 },
                text_of(1, "Eins."),
                text_of(3, "Drei."),
            ]
        );
        assert_eq!(model.stopped(), vec![false, false]);
    }

    /// A job with `text` for OpenRouter that says `way`.
    fn on(way: OpenRouterWay, text: &str) -> Job {
        Job {
            openrouter_way: Some(way),
            ..job(text)
        }
    }

    // A job for OpenRouter has to say the way its request takes there. One
    // that says none comes from an app that didn't know of the way: it may
    // have left out a sign-in for credit, whose requests go only to
    // providers that don't collect data. So it is not handed on at all.
    #[test]
    fn a_job_for_openrouter_that_says_no_way_is_not_taken() {
        let (forwarder, begun, answer) = fake();
        let queue = PostProcessQueue::new(
            Vec::new(),
            forwarding(&forwarder, &["openrouter", "anthropic"]),
            may_wait(0),
        );
        let (events, told) = sink();
        assert_eq!(
            queue.run(&at("openrouter"), job("eins"), events).err(),
            Some(ErrorCode::NotForwarded)
        );
        // What was refused is told nothing, and reached nobody.
        assert_eq!(told.try_recv(), Err(TryRecvError::Disconnected));
        assert!(begun.recv_timeout(BRIEF).is_err());

        // With its way it is handed on as any job, the way with it: also
        // the way of a key entered by hand, which adds nothing.
        for (way, text) in [
            (OpenRouterWay::Credit, "zwei"),
            (OpenRouterWay::ByHand, "drei"),
        ] {
            let (events, told) = sink();
            let _taken = queue
                .run(&at("openrouter"), on(way.clone(), text), events)
                .expect("the job is taken");
            assert_eq!(
                begins(&begun),
                Some(Call::Forward {
                    provider: "openrouter".to_string(),
                    model: "claude-haiku-5-5".to_string(),
                    key: "sk-ant-secret".to_string(),
                    job: on(way, text),
                })
            );
            answer
                .send(Reply::Done("Fertig."))
                .expect("the forwarder waits");
            assert_eq!(next(&told), finished("Fertig."));
        }

        // A job for another provider says no way and is taken as before.
        let (_four, fourth) = hand_in(&queue, &at("anthropic"), "vier");
        assert!(matches!(begins(&begun), Some(Call::Forward { .. })));
        answer
            .send(Reply::Done("Vier."))
            .expect("the forwarder waits");
        assert_eq!(next(&fourth), finished("Vier."));
    }

    // Old app, new server: the message of an app of a build before the way,
    // as it is on the wire, and beside it the message of this build.
    #[test]
    fn a_session_hands_on_to_openrouter_only_what_says_its_way() {
        let (forwarder, begun, answer) = fake();
        let queue = Arc::new(PostProcessQueue::new(
            Vec::new(),
            forwarding(&forwarder, &["openrouter", "anthropic"]),
            may_wait(0),
        ));
        let (sender, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let now = Instant::now();
        let mut session = Session::new(
            Arc::new(Pool::new(Vec::new(), Vec::new())),
            queue,
            SessionConfig {
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                limits: Limits::default(),
                max_operations: 4,
                post_process_request_bytes: 0,
                label: "way".to_string(),
            },
            Outbox::new(sender),
            now,
        );
        // An app before the way, with a key for OpenRouter: whether it was
        // signed in for credit nobody can tell from this.
        session.on_text(
            r#"{"type":"post_process","id":1,"model":{"kind":"forwarded","provider":"openrouter","model":"anthropic/claude-haiku-5.5","api_key":"sk-or-secret"},"job":{"text":"eins"}}"#,
            now,
        );
        // The same app, with another provider: as before.
        session.on_text(
            r#"{"type":"post_process","id":2,"model":{"kind":"forwarded","provider":"anthropic","model":"claude-haiku-5-5","api_key":"sk-ant-secret"},"job":{"text":"zwei"}}"#,
            now,
        );
        assert_eq!(
            begins(&begun),
            Some(Call::Forward {
                provider: "anthropic".to_string(),
                model: "claude-haiku-5-5".to_string(),
                key: "sk-ant-secret".to_string(),
                job: job("zwei"),
            })
        );
        answer
            .send(Reply::Done("Zwei."))
            .expect("the forwarder waits");
        // An app of this build: the job says its way and requires a server
        // that knows it, which this one is.
        let with_way = on(OpenRouterWay::Credit, "drei");
        let message = ClientMessage::PostProcess {
            id: 3,
            model: JobModel::Forwarded {
                provider: "openrouter".to_string(),
                model: "anthropic/claude-haiku-5.5".to_string(),
                api_key: Secret::new("sk-or-secret"),
            },
            requires: vec![OPENROUTER_WAY.to_string()],
            job: with_way.clone(),
        };
        session.on_text(&message.to_json(), now);
        assert_eq!(
            begins(&begun),
            Some(Call::Forward {
                provider: "openrouter".to_string(),
                model: "anthropic/claude-haiku-5.5".to_string(),
                key: "sk-or-secret".to_string(),
                job: with_way,
            })
        );
        answer
            .send(Reply::Done("Drei."))
            .expect("the forwarder waits");

        // Four messages: the texts come from the forwarder's threads.
        let mut said = Vec::new();
        let waiting = Instant::now();
        while said.len() < 4 && waiting.elapsed() < WAIT {
            match sent.try_recv() {
                Ok(ServerMessage::Hello { .. }) => said.push("hello".to_string()),
                Ok(ServerMessage::PostProcessDone { id, result }) => {
                    said.push(format!("{id} done: {}", result.text));
                }
                Ok(ServerMessage::PostProcessFailed {
                    id,
                    code,
                    reason,
                    status,
                    answer: _,
                }) => said.push(format!("{id} failed: {code:?} {reason:?} {status:?}")),
                Ok(other) => said.push(format!("{other:?}")),
                Err(_) => thread::sleep(Duration::from_millis(2)),
            }
        }
        // The refusal is said at once; the two texts come from two threads,
        // in whichever order they get there.
        if let Some(texts) = said.get_mut(2..) {
            texts.sort();
        }
        assert_eq!(
            said,
            [
                "hello",
                "1 failed: NotForwarded None None",
                "2 done: Zwei.",
                "3 done: Drei.",
            ]
        );
        // Only the two that were taken reached the forwarder.
        assert!(begun.recv_timeout(BRIEF).is_err());
    }
}

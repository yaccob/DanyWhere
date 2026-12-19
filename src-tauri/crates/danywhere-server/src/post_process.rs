//! DanyWhere Server: post-processing as a session sees it.
//!
//! A session hands a job in ([`PostProcessing::run`]) or has a model read
//! ahead what a job will begin with ([`PostProcessing::warm`]), and a sink
//! is told what becomes of it ([`JobEvent`]). Behind this trait the server
//! keeps a queue per model of its own and hands other jobs on to their
//! providers (`post_process_queue`); a session never waits for either.
//!
//! What computes is behind two more traits, [`OwnModel`] and [`Forwarder`]:
//! their calls block, and a thread of the queue makes them.

use std::sync::atomic::AtomicBool;

use danywhere_core::post_process_job::{Job, JobDone, JobFailure, JobModel, UnusableAnswer};
use danywhere_core::server_protocol::{ErrorCode, PostProcessOffer};
use danywhere_core::settings::Secret;

/// What becomes of a job or a warm-up that was taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEvent {
    /// It waits for its model: so many are before it, the one under way
    /// counted. Told when it joins the queue and again whenever the number
    /// changes; never to a job that runs at once.
    Queued(u32),
    /// The job ran: its text and what produced it. Its last event.
    Done(JobDone),
    /// The model has read the warm-up's job, in so many milliseconds. Its
    /// last event.
    Warmed { ms: u64 },
    /// It gave nothing. Its last event.
    Failed(JobFailed),
}

/// A job or a warm-up that gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFailed {
    /// [`ErrorCode::PostProcessFailed`] when it ran and failed;
    /// [`ErrorCode::EngineFailed`] when what was to run it broke.
    pub code: ErrorCode,
    /// Why it failed, when it ran.
    pub reason: Option<JobFailure>,
    /// The provider's status, where the reason is one.
    pub status: Option<u16>,
    /// What the model answered where that couldn't be used, for the app
    /// ([`JobError::answer`]).
    pub answer: Option<UnusableAnswer>,
    /// How long it waited for its turn, in milliseconds.
    pub waited_ms: u64,
    /// How long it ran, in milliseconds.
    pub ms: u64,
}

/// Where the events of one job go, in their order: none after its last
/// one, and none once the job is cancelled. Called on a thread of the
/// queue, or on the thread that hands the job in, before the call that
/// does so returns. It must not cancel its own job.
pub type JobEvents = Box<dyn FnMut(JobEvent) + Send>;

/// A job or a warm-up the server took, for whoever handed it in.
pub struct TakenJob(Box<dyn Fn() + Send + Sync>);

impl TakenJob {
    /// A taken job that `cancel` drops.
    pub fn new(cancel: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Box::new(cancel))
    }

    /// A taken job of which nothing is left to cancel.
    pub fn settled() -> Self {
        Self::new(|| {})
    }

    /// Drops the job: one that waits leaves its queue, one under way is
    /// told to stop where its model lets it, and what it gives goes
    /// nowhere. No event comes once this has returned. Cancelling a job
    /// twice, or one that has had its last event, is nothing.
    pub fn cancel(&self) {
        (self.0)();
    }
}

/// The server's post-processing.
pub trait PostProcessing: Send + Sync {
    /// What is on offer.
    fn offer(&self) -> PostProcessOffer;

    /// Has `model` run `job` in its turn; `events` is told what becomes of
    /// it. Never waits for a model. Refused with the code that says why
    /// ([`ErrorCode::UnknownModel`], [`ErrorCode::NotForwarded`],
    /// [`ErrorCode::QueueFull`]), and `events` is dropped uncalled.
    fn run(&self, model: &JobModel, job: Job, events: JobEvents) -> Result<TakenJob, ErrorCode>;

    /// Has `model` read ahead what `job` will begin with, before its
    /// dictation has ended. As [`PostProcessing::run`], but a warm-up never
    /// waits: a model that is busy refuses it with
    /// [`ErrorCode::QueueFull`].
    fn warm(&self, model: &JobModel, job: Job, events: JobEvents) -> Result<TakenJob, ErrorCode>;
}

/// The post-processing of a server that does none: it offers nothing, and
/// every job is answered with why not.
pub struct NoPostProcessing;

impl NoPostProcessing {
    /// Why a job for `model` isn't taken.
    fn refusal(model: &JobModel) -> ErrorCode {
        match model {
            JobModel::Own { .. } => ErrorCode::UnknownModel,
            JobModel::Forwarded { .. } => ErrorCode::NotForwarded,
        }
    }
}

impl PostProcessing for NoPostProcessing {
    fn offer(&self) -> PostProcessOffer {
        PostProcessOffer::default()
    }

    fn run(&self, model: &JobModel, _: Job, _: JobEvents) -> Result<TakenJob, ErrorCode> {
        Err(Self::refusal(model))
    }

    fn warm(&self, model: &JobModel, _: Job, _: JobEvents) -> Result<TakenJob, ErrorCode> {
        Err(Self::refusal(model))
    }
}

/// Why a job that ran failed, the provider's status where the reason is
/// one, and what its model answered where that couldn't be used without
/// losing text, which goes back to the app for its History and nowhere
/// else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobError {
    pub failure: JobFailure,
    pub status: Option<u16>,
    pub answer: Option<UnusableAnswer>,
}

impl JobError {
    /// `failure` with `status`, and no answer.
    pub const fn new(failure: JobFailure, status: Option<u16>) -> Self {
        Self {
            failure,
            status,
            answer: None,
        }
    }
}

impl From<(JobFailure, Option<u16>)> for JobError {
    fn from((failure, status): (JobFailure, Option<u16>)) -> Self {
        Self::new(failure, status)
    }
}

/// A model of the server's own that post-processes. Its calls block; the
/// thread of the model's queue makes them, one at a time.
pub trait OwnModel: Send + Sync {
    /// Runs `job` to its end. `cancelled` is set once nobody wants its text
    /// any more: a model that can stop then does, and whatever it returns
    /// is dropped. How long the job waited and ran
    /// ([`JobDone::waited_ms`], [`JobDone::ms`]) the queue says, whatever
    /// is returned here.
    fn run(&self, job: &Job, cancelled: &AtomicBool) -> Result<JobDone, JobError>;

    /// Reads ahead what `job` will begin with; it has no text yet.
    /// `cancelled` as in [`OwnModel::run`].
    fn warm(&self, job: &Job, cancelled: &AtomicBool) -> Result<(), JobError>;
}

/// What hands a job on to a provider. Its calls block; each is made on a
/// thread of its own, several at once.
pub trait Forwarder: Send + Sync {
    /// Runs `job` with the model `model` of the provider `provider`,
    /// reached with `api_key`. `cancelled` and the times as in
    /// [`OwnModel::run`].
    fn run(
        &self,
        provider: &str,
        model: &str,
        api_key: &Secret,
        job: &Job,
        cancelled: &AtomicBool,
    ) -> Result<JobDone, JobError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn job() -> Job {
        Job {
            text: "heute ist ein schöner tag".to_string(),
            ..Job::default()
        }
    }

    fn own() -> JobModel {
        JobModel::Own {
            id: "gemma-4-12b".to_string(),
        }
    }

    fn forwarded() -> JobModel {
        JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        }
    }

    /// A sink that counts what it is told.
    fn counting() -> (JobEvents, Arc<AtomicUsize>) {
        let told = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&told);
        let events: JobEvents = Box::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        });
        (events, told)
    }

    #[test]
    fn a_server_without_post_processing_offers_nothing_and_says_why_it_takes_no_job() {
        let none = NoPostProcessing;
        assert!(none.offer().is_empty());
        assert_eq!(none.offer(), PostProcessOffer::default());
        let (events, told) = counting();
        assert_eq!(
            none.run(&own(), job(), events).err(),
            Some(ErrorCode::UnknownModel)
        );
        let (events, _) = counting();
        assert_eq!(
            none.run(&forwarded(), job(), events).err(),
            Some(ErrorCode::NotForwarded)
        );
        let (events, _) = counting();
        assert_eq!(
            none.warm(&own(), job(), events).err(),
            Some(ErrorCode::UnknownModel)
        );
        let (events, _) = counting();
        assert_eq!(
            none.warm(&forwarded(), job(), events).err(),
            Some(ErrorCode::NotForwarded)
        );
        // What was refused is told nothing.
        assert_eq!(told.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_taken_job_is_cancelled_through_what_it_was_made_with() {
        let cancels = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&cancels);
        let taken = TakenJob::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(cancels.load(Ordering::SeqCst), 0);
        taken.cancel();
        assert_eq!(cancels.load(Ordering::SeqCst), 1);
        // Of a settled one nothing is left to cancel.
        TakenJob::settled().cancel();
        assert_eq!(cancels.load(Ordering::SeqCst), 1);
    }
}

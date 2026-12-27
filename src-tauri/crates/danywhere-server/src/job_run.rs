//! DanyWhere Server: one job against whoever holds its model.
//!
//! What the server's two runners share (`llm_host`: a model of its own in a
//! helper process; `forward`: a provider's model): the provider as the flow
//! of `danywhere-llm` asks it ([`AskedProvider`]), the flow run to its end
//! on the program's runtime from a thread that blocks ([`run_blocking`]),
//! and what its outcome is on the wire ([`result_of`]).
//!
//! Nothing a job carries reaches the log from here. A provider's or the
//! helper's error text may repeat the prompt, so only the reason found in
//! it is kept ([`without_words`]).

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use danywhere_core::openrouter_way::OpenRouterWay;
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::post_process_job::{Job, JobDone, JobFailure, JobRequest, UnusableAnswer};
use danywhere_core::settings::PostProcessProvider;
use danywhere_llm::client::{self, ReasoningRequest};
use danywhere_llm::flow::{self, Answer, AnswerForm, AskError, Outcome};
use danywhere_llm::openrouter;
use tokio::runtime::Handle;

use crate::post_process::JobError;

/// How often a runner looks whether its job was cancelled.
const CANCEL_TICK: Duration = Duration::from_millis(20);

/// How long a job may take that names no limit of its own ("whatever its
/// runner allows", `Job::time_limit_ms`): no request holds a model's queue
/// for good.
pub const LONGEST_JOB: Duration = Duration::from_secs(600);

/// What a runner returns for a job that was cancelled. The queue drops it:
/// nobody is told what became of a cancelled job.
pub(crate) const CANCELLED: JobError = JobError::new(JobFailure::Unknown, None);

/// `time` in milliseconds.
fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// `reason` without a provider's own words. [`FailureReason::Other`]
/// carries the start of an error answer, which may repeat what was sent;
/// the reason stays "an error with a text of its own", and the text stays
/// with the provider.
pub(crate) fn without_words(reason: FailureReason) -> FailureReason {
    match reason {
        FailureReason::Other(_) => FailureReason::Other(String::new()),
        reason => reason,
    }
}

/// A provider as the flow asks it, through the providers' client: where it
/// is reached and how it is spoken to, its model, its key, and what the
/// request says about reasoning.
pub(crate) struct AskedProvider<'a> {
    /// Its id is the one the frame, the limits and the reasons go by.
    pub provider: &'a PostProcessProvider,
    pub model: &'a str,
    pub api_key: &'a str,
    /// The effort the job asks for.
    pub effort: Option<&'a str>,
    /// The bytes of the text the answer has to hold (`flow::answer_bytes`).
    pub answer_bytes: usize,
    /// Whether a request goes with a system message and the answer's
    /// schema (`claude_at_openrouter::takes_schema` for a post-processing).
    pub structured: bool,
    /// Without an effort, ask the provider to skip reasoning.
    pub disable_reasoning: bool,
    /// The way the job's request takes at OpenRouter, where that is the
    /// provider (`Job::way_at`); `None` for any other, and for a model of
    /// the server's own. It says what every request of the job carries
    /// besides: the free models to fall back on, or the data policy with
    /// credit.
    pub openrouter_way: Option<&'a OpenRouterWay>,
    /// What the provider refused while the server runs, kept by whoever
    /// asks it (a forwarder, a model of the server's own), so a level or
    /// field refused once isn't sent again.
    pub effort_memory: &'a EffortMemory,
}

impl AskedProvider<'_> {
    fn reasoning(&self, answer_limit: Option<u64>) -> ReasoningRequest {
        ReasoningRequest {
            disable_by_default: self.disable_reasoning,
            effort: self.effort.map(str::to_string),
            // Built here from the way, with the function the app builds
            // them with: no field of a request comes off the wire.
            extra_fields: self
                .openrouter_way
                .map(OpenRouterWay::request_fields)
                .unwrap_or_default(),
            answer_limit,
            answer_bytes: self.answer_bytes,
            effort_memory: self.effort_memory.clone(),
        }
    }

    /// Why a request failed: the reason found in the provider's answer,
    /// whose words go no further. A 429 on OpenRouter's free way may be
    /// the free models' daily limit: the key info then tells, asked once at
    /// the provider's own site with the key of the job, as the app asks it
    /// (`danywhere_llm::openrouter`). What it answered, and why it could
    /// not be read, stays out of the log: the answer is a provider's, and
    /// the line would say which way a job took. (Only a connection that
    /// failed leaves the transport's own line, with the address and no
    /// key.)
    async fn reason(&self, error: &str) -> FailureReason {
        let reason =
            classify_provider_error(&self.provider.id, error, !self.api_key.trim().is_empty());
        let refined = openrouter::refine_failure(
            self.openrouter_way,
            self.provider,
            self.api_key,
            error,
            reason,
        )
        .await;
        without_words(refined.reason)
    }
}

impl flow::Model for AskedProvider<'_> {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    fn structured(&self) -> bool {
        self.structured
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        match client::send_chat_completion_with_schema(
            self.provider,
            self.api_key.to_string(),
            self.model,
            user,
            Some(system),
            Some(schema),
            &self.reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Json,
            }),
            Err(error) => Err(AskError::Failed(self.reason(&error).await)),
        }
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        match client::send_chat_completion(
            self.provider,
            self.api_key.to_string(),
            self.model,
            message,
            &self.reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Text,
            }),
            Err(error) => Err(AskError::Failed(self.reason(&error).await)),
        }
    }
}

/// Waits for `work`, unless `cancelled` is set before it is done: then the
/// work is dropped where it is (a request under way is let go), and `None`
/// says so.
pub(crate) async fn unless_cancelled<F: Future>(
    cancelled: &AtomicBool,
    work: F,
) -> Option<F::Output> {
    tokio::pin!(work);
    let mut ticks = tokio::time::interval(CANCEL_TICK);
    loop {
        tokio::select! {
            // Work that is done counts, whatever was set meanwhile.
            biased;
            output = &mut work => return Some(output),
            _ = ticks.tick() => {
                if cancelled.load(Ordering::SeqCst) {
                    return None;
                }
            }
        }
    }
}

/// What the flow's `outcome` is on the wire: a job's text and the request
/// that gave it, or why it failed.
pub(crate) fn result_of(outcome: Outcome) -> Result<JobDone, JobError> {
    match outcome {
        Outcome::Done(done) => Ok(JobDone {
            text: done.text,
            // The ids of History's entries a request carried mean something
            // on the computer that made the job only, and stay off the wire.
            request: JobRequest {
                system: done.request.system,
                user: done.request.user,
            },
            prompt: done.prompt,
            effort_refused: done.effort_refused,
            // How long it waited and ran is the queue's to say.
            waited_ms: 0,
            ms: 0,
        }),
        Outcome::Failed(reason) => Err(JobFailure::of(&reason).into()),
        Outcome::TimedOut(_) => Err(JobError::new(JobFailure::Timeout, None)),
        // No text and no instruction: nobody was asked. The app skips such
        // a dictation itself and sends no job for it; asked all the same,
        // the server says what the frame has a model say of an empty
        // dictation, nothing.
        Outcome::Skipped => Err(JobError::new(JobFailure::EmptyReply, None)),
    }
}

/// Runs `job` against `model` to its end, on `runtime`: from a thread that
/// may block and is none of the runtime's (the queue's). The job's time
/// limit is the flow's to keep; a job that names none gets `longest`. Once
/// `cancelled` is set the request is dropped and [`CANCELLED`] comes back.
pub(crate) fn run_blocking<M: flow::Model>(
    runtime: &Handle,
    job: &Job,
    model: &M,
    longest: Duration,
    cancelled: &AtomicBool,
) -> Result<JobDone, JobError> {
    let limited;
    let job = if job.time_limit_ms == 0 {
        limited = Job {
            time_limit_ms: millis(longest).max(1),
            ..job.clone()
        };
        &limited
    } else {
        job
    };
    // Whatever the provider answers stays out of the log, as everywhere
    // (`danywhere_core::log_without_words`); an answer that couldn't be
    // used goes back to the app with the failure, for its History.
    let kept = KeptAnswer {
        model,
        answer: std::sync::Mutex::new(None),
    };
    let running = flow::run_job(job, &kept);
    match runtime.block_on(unless_cancelled(cancelled, running)) {
        Some(outcome) => {
            let failed = matches!(outcome, Outcome::Failed(_));
            result_of(outcome).map_err(|error| JobError {
                answer: kept.taken().filter(|_| failed),
                ..error
            })
        }
        None => Err(CANCELLED),
    }
}

/// `model`, keeping what it answered where that couldn't be used without
/// losing text (`flow::Model::answer_unusable`): in memory only, until the
/// job's failure takes it to the app.
struct KeptAnswer<'a, M> {
    model: &'a M,
    answer: std::sync::Mutex<Option<UnusableAnswer>>,
}

impl<M: flow::Model> KeptAnswer<'_, M> {
    /// The answer kept, if one was.
    fn taken(&self) -> Option<UnusableAnswer> {
        self.answer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

impl<M: flow::Model> flow::Model for KeptAnswer<'_, M> {
    fn provider_id(&self) -> &str {
        self.model.provider_id()
    }

    fn structured(&self) -> bool {
        self.model.structured()
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.model
            .ask_structured(system, user, schema, answer_limit)
            .await
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.model.ask(message, answer_limit).await
    }

    fn answer_unusable(&self, answer: &str) {
        *self
            .answer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(UnusableAnswer::new(answer));
        self.model.answer_unusable(answer);
    }

    fn every_term(&self) -> bool {
        self.model.every_term()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    use danywhere_core::history_versions::SentRequest;

    #[test]
    fn a_text_goes_back_with_the_request_that_gave_it() {
        let done = flow::Done {
            text: "Heute ist ein schöner Tag.".to_string(),
            request: SentRequest {
                system: Some("Correct the punctuation.".to_string()),
                user: "<transcript>\nheute ist ein schöner tag\n</transcript>".to_string(),
                // Ids of History's entries mean nothing on a server.
                context_entry_ids: vec![7, 8],
            },
            prompt: "Correct the punctuation.".to_string(),
            effort_refused: true,
        };
        assert_eq!(
            result_of(Outcome::Done(done)),
            Ok(JobDone {
                text: "Heute ist ein schöner Tag.".to_string(),
                request: JobRequest {
                    system: Some("Correct the punctuation.".to_string()),
                    user: "<transcript>\nheute ist ein schöner tag\n</transcript>".to_string(),
                },
                prompt: "Correct the punctuation.".to_string(),
                effort_refused: true,
                // The queue says how long it waited and ran.
                waited_ms: 0,
                ms: 0,
            })
        );
    }

    #[test]
    fn a_failure_goes_back_as_its_code_and_a_status_beside_it() {
        assert_eq!(
            result_of(Outcome::Failed(FailureReason::RateLimited)),
            Err(JobError::new(JobFailure::RateLimited, None))
        );
        assert_eq!(
            result_of(Outcome::Failed(FailureReason::Status(503))),
            Err(JobError::new(JobFailure::Status, Some(503)))
        );
        assert_eq!(
            result_of(Outcome::Failed(FailureReason::TooLongForLocalModel)),
            Err(JobError::new(JobFailure::TooLongForLocalModel, None))
        );
        assert_eq!(
            result_of(Outcome::TimedOut(Duration::from_secs(60))),
            Err(JobError::new(JobFailure::Timeout, None))
        );
    }

    // The app sends no such job: it skips a dictation without speech and
    // without an instruction itself. Asked all the same, the server says
    // what the frame has the model say of an empty dictation: nothing.
    #[test]
    fn a_job_with_nothing_to_do_is_an_empty_reply() {
        assert_eq!(
            result_of(Outcome::Skipped),
            Err(JobError::new(JobFailure::EmptyReply, None))
        );
    }

    #[test]
    fn a_provider_s_words_stay_with_the_provider() {
        let echoed = FailureReason::other("the prompt was: Schwalbenschwanz");
        assert!(matches!(&echoed, FailureReason::Other(text) if text.contains("Schwalbenschwanz")));
        let kept = without_words(echoed);
        assert_eq!(kept, FailureReason::Other(String::new()));
        // It is still "an error with a text of its own" on the wire.
        assert_eq!(JobFailure::of(&kept), (JobFailure::Other, None));
        // Every other reason is as it was.
        for reason in [
            FailureReason::Status(500),
            FailureReason::KeyRefused,
            FailureReason::Unknown,
        ] {
            assert_eq!(without_words(reason.clone()), reason);
        }
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime")
    }

    #[test]
    fn work_that_is_done_gives_what_it_gave() {
        let runtime = runtime();
        let cancelled = AtomicBool::new(false);
        let given = runtime
            .handle()
            .block_on(unless_cancelled(&cancelled, async { 7 }));
        assert_eq!(given, Some(7));
    }

    #[test]
    fn work_that_is_cancelled_is_dropped_where_it_is() {
        let runtime = runtime();
        let cancelled = Arc::new(AtomicBool::new(false));
        let setter = {
            let cancelled = Arc::clone(&cancelled);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                cancelled.store(true, Ordering::SeqCst);
            })
        };
        /// Says when the work it lives in is dropped.
        struct Dropped(Arc<AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let work = {
            let dropped = Dropped(Arc::clone(&dropped));
            async move {
                let _dropped = dropped;
                tokio::time::sleep(Duration::from_secs(60)).await;
                7
            }
        };
        let began = Instant::now();
        let given = runtime
            .handle()
            .block_on(unless_cancelled(&cancelled, work));
        setter.join().expect("the setter ended");
        assert_eq!(given, None);
        assert!(began.elapsed() < Duration::from_secs(10), "it waited on");
        assert!(dropped.load(Ordering::SeqCst), "the work was not let go");
    }

    /// A model of the server's that answers each question with `answer`,
    /// as a model behind the schema's grammar does.
    struct Answering(&'static str);

    impl flow::Model for Answering {
        fn provider_id(&self) -> &str {
            danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID
        }

        fn structured(&self) -> bool {
            true
        }

        async fn ask_structured(
            &self,
            _: String,
            _: String,
            _: serde_json::Value,
            _: Option<u64>,
        ) -> Result<Answer, AskError> {
            Ok(Answer {
                content: Some(self.0.to_string()),
                effort_ignored: false,
                form: AnswerForm::Json,
            })
        }

        async fn ask(&self, _: String, _: Option<u64>) -> Result<Answer, AskError> {
            Ok(Answer {
                content: Some(self.0.to_string()),
                effort_ignored: false,
                form: AnswerForm::Text,
            })
        }
    }

    fn job_of(text: &str) -> Job {
        Job {
            text: text.to_string(),
            prompts: vec![danywhere_core::post_process_job::JobPrompt {
                name: "Clean Up".to_string(),
                text: "Correct the punctuation.".to_string(),
            }],
            time_limit_ms: 30_000,
            ..Job::default()
        }
    }

    #[test]
    fn an_answer_that_would_lose_text_goes_back_with_the_failure() {
        let runtime = runtime();
        let not_cancelled = AtomicBool::new(false);
        let run = |answer: &'static str| {
            run_blocking(
                runtime.handle(),
                &job_of("ich schicke dir den vertrag morgen"),
                &Answering(answer),
                LONGEST_JOB,
                &not_cancelled,
            )
        };
        let failed = run(r#"{"parts":[]}"#).expect_err("an empty list gives no text");
        assert_eq!(failed.failure, JobFailure::EmptyReply);
        assert_eq!(
            failed.answer.as_ref().map(UnusableAnswer::text),
            Some(r#"{"parts":[]}"#)
        );
        // An answer `reply_check` turns down: no letter of a dictation of
        // six words.
        let turned_down = run(r#"{"parts":["…"]}"#).expect_err("no text");
        assert_eq!(turned_down.failure, JobFailure::ImplausibleReply);
        assert_eq!(
            turned_down.answer.as_ref().map(UnusableAnswer::text),
            Some("…")
        );
        // A text that went through keeps nothing, nor would its failure.
        assert!(run(r#"{"parts":["Ich schicke dir den Vertrag morgen."]}"#).is_ok());
    }
}

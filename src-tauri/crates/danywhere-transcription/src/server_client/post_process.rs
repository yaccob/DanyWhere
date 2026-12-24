//! DanyWhere: a DanyWhere server's post-processing, as the core's
//! `ServerPostProcess` (`danywhere_core::post_process_place`).
//!
//! A job goes to the server over the session that is open, once, and its
//! answer comes back to whoever waits. A job waits for no session: without
//! one it is lost at once, and the core's rule says what follows.
//!
//! **Waiting for a session** is a step of its own, before any job
//! (`offer_within`): whoever is about to post-process and finds no session
//! (the app just started, or the connection went) waits for one as a run of
//! a whole recording does (`runs`), three seconds as the core asks for
//! (`post_process_place::SESSION_WAIT`), and has the link dial meanwhile.
//! Nothing was sent by then, so nothing can run twice.
//!
//! **Never a second time.** A job whose session ends before its answer is
//! lost, and is not sent again in the next session (unlike a run of a whole
//! recording, `runs`): it would run twice, and with a provider behind the
//! server it would cost twice.
//!
//! **Who waits where.** The session runs on the client's own thread and
//! runtime; whoever asks waits on theirs, and the time limit runs there.
//! Giving up (the limit, or a future that is dropped) tells the server to
//! drop the job.
//!
//! **A warm-up** is sent and forgotten: nobody waits for its answer, and it
//! keeps no session awake.
//!
//! **The log** names a job by its number, its model's kind and id, its size,
//! codes and times. Nothing of a job's content has a way into a log line
//! here: no text, prompt, instruction, term, context or key.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_process_job::{Job, JobDone, JobFailure, JobModel, UnusableAnswer};
use danywhere_core::post_process_place::{ServerJobError, ServerOffer, ServerPostProcess};
use danywhere_core::server_protocol::{
    required_by, ClientMessage, ErrorCode, OpId, PostProcessOffer,
};
use log::{debug, info};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;

use super::link::Command;
use super::runs::session_by;
use super::{LinkState, ServerClient};

/// How a job ended, for whoever waits for it.
pub(super) type JobAnswer = Result<JobDone, ServerJobError>;

/// How the log names the model of a post-processing: its kind and its id;
/// for a provider's model the provider's id. Never the key, and never the
/// provider's model.
fn in_log(model: &JobModel) -> String {
    match model {
        JobModel::Own { id } => format!("own model {id}"),
        JobModel::Forwarded { provider, .. } => format!("handed on to {provider}"),
    }
}

/// Whether a message of `bytes` is more than the server of `offer` takes:
/// counted as the server counts, the bytes of the text message.
fn too_large(bytes: usize, offer: &PostProcessOffer) -> bool {
    let limit = usize::try_from(offer.request_bytes).unwrap_or(usize::MAX);
    limit > 0 && bytes > limit
}

/// What a `post_process.failed` says to whoever waits: with the code "it
/// ran and failed" the reason why, unknown where the server names none;
/// with any other code that the server didn't take the job.
fn failure(
    code: ErrorCode,
    reason: Option<JobFailure>,
    status: Option<u16>,
    answer: Option<UnusableAnswer>,
) -> ServerJobError {
    match code {
        ErrorCode::PostProcessFailed => {
            let reason = reason.map_or(FailureReason::Unknown, |reason| reason.reason(status));
            // What the server's model answered and couldn't be used goes
            // to History, as from a provider asked here.
            match answer {
                Some(answer) => ServerJobError::Unusable { reason, answer },
                None => ServerJobError::Failed(reason),
            }
        }
        code => ServerJobError::Refused(code),
    }
}

/// The post-processings of one session that the server hasn't answered yet.
/// They go with the session: whoever waits for a job sees its reply gone,
/// and nothing of them reaches the next session.
#[derive(Default)]
pub(super) struct Pending {
    /// The jobs under way, and who waits for each.
    jobs: HashMap<OpId, oneshot::Sender<JobAnswer>>,
    /// The warm-ups under way. Nobody waits for them.
    warming: HashSet<OpId>,
}

impl Pending {
    /// The job `id` went out; `reply` gets its answer.
    pub(super) fn sent(&mut self, id: OpId, reply: oneshot::Sender<JobAnswer>) {
        self.jobs.insert(id, reply);
    }

    /// The warm-up `id` went out.
    pub(super) fn warming(&mut self, id: OpId) {
        self.warming.insert(id);
    }

    /// Whoever asked for the job `id` waits no longer. Whether the server
    /// is still at it, and is to be told.
    pub(super) fn dropped(&mut self, id: OpId) -> bool {
        self.jobs.remove(&id).is_some()
    }

    /// Whether a job waits for its answer: the session is busy then, and a
    /// connection that died must be seen as fast as during a recording. A
    /// warm-up doesn't count.
    pub(super) fn waiting(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// `post_process.queued`: the job waits for its model. No answer, and
    /// nothing for whoever waits.
    pub(super) fn queued(&self, id: OpId, position: u32) {
        if self.jobs.contains_key(&id) {
            debug!(
                "Post-processing {id} waits for its model at the DanyWhere server, {position} before it"
            );
        }
    }

    /// `post_process.done`.
    pub(super) fn done(&mut self, id: OpId, result: JobDone) {
        if let Some(reply) = self.jobs.remove(&id) {
            debug!(
                "Post-processing {id}: the DanyWhere server answered (waited {} ms, ran {} ms)",
                result.waited_ms, result.ms
            );
            let _ = reply.send(Ok(result));
        }
    }

    /// `post_process.failed`, for a job or a warm-up.
    pub(super) fn failed(
        &mut self,
        id: OpId,
        code: ErrorCode,
        reason: Option<JobFailure>,
        status: Option<u16>,
        answer: Option<UnusableAnswer>,
    ) {
        if let Some(reply) = self.jobs.remove(&id) {
            // Codes and a provider's status, and of an answer its length:
            // nothing of the dictation.
            info!(
                "Post-processing {id}: the DanyWhere server gave no text ({code:?}, reason {reason:?}, status {status:?}, answer {answer:?})"
            );
            let _ = reply.send(Err(failure(code, reason, status, answer)));
        } else if self.warming.remove(&id) {
            debug!("Warm-up {id}: the DanyWhere server's model read nothing ahead ({code:?})");
        }
    }

    /// `post_process.warmed`.
    pub(super) fn warmed(&mut self, id: OpId, ms: u64) {
        if self.warming.remove(&id) {
            debug!("Warm-up {id}: the DanyWhere server's model has read ahead ({ms} ms)");
        }
    }

    /// `error` with the number `id`.
    pub(super) fn refused(&mut self, id: OpId, code: ErrorCode) {
        if let Some(reply) = self.jobs.remove(&id) {
            info!("Post-processing {id}: the DanyWhere server refused it ({code:?})");
            let _ = reply.send(Err(ServerJobError::Refused(code)));
        } else if self.warming.remove(&id) {
            debug!("Warm-up {id}: the DanyWhere server refused it ({code:?})");
        }
    }

    /// How many warm-ups the server hasn't answered.
    #[cfg(test)]
    fn warm_ups(&self) -> usize {
        self.warming.len()
    }
}

/// A job whose answer someone waits for. Dropped before the answer came
/// (the time ran out, or whoever asked stopped waiting), it has the server
/// drop the job.
struct Waiting {
    id: OpId,
    commands: UnboundedSender<Command>,
    /// The answer came, or the session that knew the job is gone: there is
    /// nothing left to drop.
    over: bool,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if !self.over {
            let _ = self.commands.send(Command::DropPostProcess { id: self.id });
        }
    }
}

impl ServerClient {
    /// [`ServerPostProcess::run`]: `job` for `model` over the session that
    /// is open, once, and its answer, `limit` at most.
    async fn post_process(&self, model: JobModel, job: Job, limit: Duration) -> JobAnswer {
        let Some(offer) = ServerPostProcess::offer(self) else {
            debug!("A post-processing found no session with the DanyWhere server open");
            return Err(ServerJobError::Lost { sent: false });
        };
        let id = self.next_id();
        let named = in_log(&model);
        // Made here, by whoever asks: the link's task only passes it on.
        // What the job requires of a server goes with it
        // (`server_protocol::required_by`): one that doesn't know a value
        // the job carries refuses it rather than run it without.
        let message = ClientMessage::PostProcess {
            id,
            model,
            requires: required_by(&job),
            job,
        }
        .to_json();
        let bytes = message.len();
        // The server would refuse it with the same code. Not sending it
        // spares the line a message nobody takes, and the session one far
        // past the limit, which ends the connection instead of the job.
        if too_large(bytes, &offer.post_process) {
            info!(
                "Post-processing {id} ({named}) is not sent: {bytes} bytes, and the DanyWhere server takes {}",
                offer.post_process.request_bytes
            );
            // Not the server's refusal of a job it got: this one never
            // left the computer, and History says so.
            return Err(ServerJobError::NotSent(ErrorCode::RequestTooLarge));
        }
        debug!("Post-processing {id} goes to the DanyWhere server: {named}, {bytes} bytes");
        let commands = &self.0.commands;
        let (reply, answer) = oneshot::channel();
        // A link without a session answers that the job is lost unsent
        // (`link::without_a_session`): the session went since the look at
        // its offer above.
        if commands
            .send(Command::PostProcess { id, message, reply })
            .is_err()
        {
            // The link's task is gone: nothing takes a job any more.
            info!("Post-processing {id}: the link to the DanyWhere server is gone");
            return Err(ServerJobError::Lost { sent: false });
        }
        let mut waiting = Waiting {
            id,
            commands: commands.clone(),
            over: false,
        };
        // The limit runs here, on the runtime of whoever asks; the session
        // runs on the client's own.
        match tokio::time::timeout(limit, answer).await {
            Ok(Ok(answer)) => {
                waiting.over = true;
                answer
            }
            // The session that took the job ended with it unanswered. Never
            // a second time: it may have run, and cost, already.
            Ok(Err(_)) => {
                waiting.over = true;
                info!(
                    "Post-processing {id}: the session with the DanyWhere server ended before its answer"
                );
                Err(ServerJobError::Lost { sent: true })
            }
            // `waiting` goes, and tells the server.
            Err(_) => {
                info!("Post-processing {id}: no answer of the DanyWhere server within {limit:?}");
                Err(ServerJobError::TimedOut)
            }
        }
    }
}

impl ServerPostProcess for ServerClient {
    fn offer(&self) -> Option<ServerOffer> {
        match &self.0.status.borrow().state {
            LinkState::Connected(hello) => Some(ServerOffer {
                server: hello.server.clone(),
                post_process: hello.post_process.clone(),
            }),
            _ => None,
        }
    }

    /// Waits as a run of a whole recording waits for its session
    /// (`runs::session_by`): the link is asked to dial now, and again at a
    /// steady pace, since its own attempts grow further apart than anyone
    /// can wait. The wait runs on the runtime of whoever asks.
    fn offer_within(
        &self,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>> {
        Box::pin(async move {
            if let Some(offer) = ServerPostProcess::offer(self) {
                return Some(offer);
            }
            let begun = tokio::time::Instant::now();
            if session_by(self, begun + wait).await.is_some() {
                debug!(
                    "A post-processing waited {:?} for a session with the DanyWhere server",
                    begun.elapsed()
                );
            } else if self.state() != LinkState::Off {
                info!(
                    "A post-processing found no session with the DanyWhere server within {wait:?}"
                );
            }
            // The session that opened may be gone again: what is open now.
            ServerPostProcess::offer(self)
        })
    }

    fn run(
        &self,
        model: JobModel,
        job: Job,
        limit: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
        Box::pin(self.post_process(model, job, limit))
    }

    /// Sent and forgotten; without a session nothing happens. A warm-up the
    /// server wouldn't take for its size is not sent, as a job isn't.
    fn warm(&self, model: JobModel, job: Job) {
        let Some(offer) = ServerPostProcess::offer(self) else {
            return;
        };
        let id = self.next_id();
        let named = in_log(&model);
        let message = ClientMessage::PostProcessWarm {
            id,
            model,
            requires: required_by(&job),
            job,
        }
        .to_json();
        let bytes = message.len();
        if too_large(bytes, &offer.post_process) {
            debug!(
                "Warm-up {id} ({named}) is not sent: {bytes} bytes, and the DanyWhere server takes {}",
                offer.post_process.request_bytes
            );
            return;
        }
        debug!("Warm-up {id} goes to the DanyWhere server: {named}, {bytes} bytes");
        let _ = self.0.commands.send(Command::Warm { id, message });
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{
        by_hand, client, connected, connected_offering, hello, llm_offer, offer, target, until,
        Guest, MemoryDial, Said, LLM, PREVIEW,
    };
    use super::super::ServerRuns;
    use super::*;

    use danywhere_core::dictation_context::WordReplacement;
    use danywhere_core::openrouter_way::OpenRouterWay;
    use danywhere_core::post_process_job::{JobContext, JobPrompt, JobRequest};
    use danywhere_core::post_process_place::SESSION_WAIT;
    use danywhere_core::server_protocol::{ServerMessage, OPENROUTER_WAY};
    use danywhere_core::settings::Secret;
    use danywhere_core::speech_engine::{SpeechEngine, StreamRequest};
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    const LIMIT: Duration = Duration::from_secs(60);

    /// The server's own model.
    fn own() -> JobModel {
        JobModel::Own {
            id: LLM.to_string(),
        }
    }

    /// A provider's model, with the profile's key.
    fn forwarded() -> JobModel {
        JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        }
    }

    /// A job with every part a job has.
    fn job() -> Job {
        Job {
            text: "heute ist ein schöner tag".to_string(),
            instruction: Some("mach daraus eine Liste".to_string()),
            prompts: vec![JobPrompt {
                name: "Clean Up".to_string(),
                text: "Correct the punctuation.".to_string(),
            }],
            known_terms: vec!["DanyWhere".to_string()],
            context: Some(JobContext {
                parts: Vec::new(),
                earlier: vec!["Gestern war es kalt.".to_string()],
                word_replacements: vec![WordReplacement {
                    original: "scharplight".to_string(),
                    replacement: "Sharplight".to_string(),
                }],
                pieces: Vec::new(),
                older_selection: None,
            }),
            effort: Some("low".to_string()),
            // No job for OpenRouter: it says no way there.
            openrouter_way: None,
            time_limit_ms: 60_000,
            name_check: None,
            request_id: Some("t3st1d".to_string()),
        }
    }

    /// OpenRouter's model, with the profile's key.
    fn at_openrouter() -> JobModel {
        JobModel::Forwarded {
            provider: "openrouter".to_string(),
            model: "anthropic/claude-haiku-5.5".to_string(),
            api_key: Secret::new("sk-or-secret"),
        }
    }

    /// [`job`] as it goes to OpenRouter on `way`.
    fn job_on(way: OpenRouterWay) -> Job {
        Job {
            openrouter_way: Some(way),
            ..job()
        }
    }

    /// A job with this text and nothing else.
    fn only(text: &str) -> Job {
        Job {
            text: text.to_string(),
            ..Job::default()
        }
    }

    fn result(text: &str) -> JobDone {
        JobDone {
            text: text.to_string(),
            request: JobRequest {
                system: Some("Correct the punctuation.".to_string()),
                user: "heute ist ein schöner tag".to_string(),
            },
            prompt: "Correct the punctuation.".to_string(),
            effort_refused: false,
            waited_ms: 40,
            ms: 900,
        }
    }

    fn done(id: OpId, text: &str) -> ServerMessage {
        ServerMessage::PostProcessDone {
            id,
            result: result(text),
        }
    }

    /// `post_process.failed` with `code` and nothing else.
    fn refused(id: OpId, code: ErrorCode) -> ServerMessage {
        ServerMessage::PostProcessFailed {
            id,
            code,
            reason: None,
            status: None,
            answer: None,
        }
    }

    type Running = JoinHandle<Result<JobDone, ServerJobError>>;

    /// A job under way in a task.
    fn start(client: &ServerClient, model: JobModel, job: Job, limit: Duration) -> Running {
        let client = client.clone();
        tokio::spawn(async move { client.run(model, job, limit).await })
    }

    /// The job's message as `guest` gets it: its number, its model, what it
    /// requires and the job.
    async fn asked(guest: &mut Guest) -> (OpId, JobModel, Vec<String>, Job) {
        let Said::Text(ClientMessage::PostProcess {
            id,
            model,
            requires,
            job,
        }) = guest.next().await
        else {
            panic!("a post-processing is asked for first");
        };
        (id, model, requires, job)
    }

    /// The warm-up's message as `guest` gets it.
    async fn asked_to_warm(guest: &mut Guest) -> (OpId, JobModel, Vec<String>, Job) {
        let Said::Text(ClientMessage::PostProcessWarm {
            id,
            model,
            requires,
            job,
        }) = guest.next().await
        else {
            panic!("a warm-up is asked for first");
        };
        (id, model, requires, job)
    }

    fn open(client: &ServerClient) -> bool {
        matches!(client.state(), LinkState::Connected(_))
    }

    // ---- The offer ----

    #[tokio::test(start_paused = true)]
    async fn the_offer_names_the_server_and_what_it_post_processes_with() {
        let (client, _dial, _arrivals, _guest) = connected_offering(llm_offer()).await;
        assert_eq!(
            ServerPostProcess::offer(&client),
            Some(ServerOffer {
                server: "testserver".to_string(),
                post_process: llm_offer(),
            })
        );
        let LinkState::Connected(hello) = client.state() else {
            panic!("a session is open");
        };
        assert_eq!(hello.post_process, llm_offer());
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_session_there_is_no_offer() {
        // No server set.
        let (client, dial, mut arrivals) = client();
        assert_eq!(ServerPostProcess::offer(&client), None);
        // A server set that nothing answers at.
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        assert_eq!(ServerPostProcess::offer(&client), None);
        // A session that was open and is gone.
        dial.new_line();
        let mut guest = arrivals.accept_offering(offer(), llm_offer()).await;
        until("the session", || open(&client)).await;
        dial.line().unreachable(true);
        guest.close();
        until("the loss", || !open(&client)).await;
        assert_eq!(ServerPostProcess::offer(&client), None);
    }

    // ---- Waiting for a session ----

    /// The offer of the test server's session.
    fn the_offer() -> Option<ServerOffer> {
        Some(ServerOffer {
            server: "testserver".to_string(),
            post_process: llm_offer(),
        })
    }

    /// A wait for a session's offer, under way in a task.
    fn waiting(client: &ServerClient, wait: Duration) -> JoinHandle<Option<ServerOffer>> {
        let client = client.clone();
        tokio::spawn(async move { client.offer_within(wait).await })
    }

    #[test]
    fn a_post_processing_waits_for_a_session_as_long_as_a_run_does() {
        assert_eq!(SESSION_WAIT, super::super::runs::RECOVER);
    }

    #[tokio::test(start_paused = true)]
    async fn with_a_session_open_its_offer_comes_at_once() {
        let (client, dial, _arrivals, _guest) = connected_offering(llm_offer()).await;
        let dials = dial.dials();
        let begun = Instant::now();
        assert_eq!(client.offer_within(SESSION_WAIT).await, the_offer());
        assert_eq!(begun.elapsed(), Duration::ZERO);
        assert_eq!(dial.dials(), dials);
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_server_set_nobody_waits_for_a_session() {
        let (client, dial, _arrivals) = client();
        let begun = Instant::now();
        assert_eq!(client.offer_within(SESSION_WAIT).await, None);
        assert!(begun.elapsed() < Duration::from_millis(100));
        assert_eq!(dial.dials(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_session_its_offer_is_waited_for_three_seconds_and_no_longer() {
        let (client, dial, _arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let dials = dial.dials();
        let begun = Instant::now();
        assert_eq!(client.offer_within(SESSION_WAIT).await, None);
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(3) && took <= Duration::from_millis(3500),
            "{took:?}"
        );
        // It asked the link to dial all that time, not only once.
        assert!(dial.dials() >= dials + 4, "{} dials", dial.dials() - dials);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_shorter_than_three_seconds_ends_when_it_was_told_to() {
        let (client, dial, _arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let begun = Instant::now();
        assert_eq!(client.offer_within(Duration::from_secs(1)).await, None);
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(1) && took <= Duration::from_millis(1500),
            "{took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_opens_within_the_wait_gives_its_offer() {
        let (client, dial, mut arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        // Long enough that the link dials only every ten seconds by itself.
        tokio::time::sleep(Duration::from_secs(60)).await;
        let begun = Instant::now();
        let waited = waiting(&client, SESSION_WAIT);
        tokio::time::sleep(Duration::from_secs(2)).await;
        dial.new_line();
        let _guest = arrivals.accept_offering(offer(), llm_offer()).await;
        assert_eq!(waited.await.unwrap(), the_offer());
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(2) && took < Duration::from_secs(3),
            "{took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_goes_to_the_session_that_was_waited_for() {
        let (client, dial, mut arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        tokio::time::sleep(Duration::from_secs(60)).await;
        let waited = waiting(&client, SESSION_WAIT);
        tokio::time::sleep(Duration::from_secs(1)).await;
        dial.new_line();
        let mut guest = arrivals.accept_offering(offer(), llm_offer()).await;
        assert_eq!(waited.await.unwrap(), the_offer());
        // The job that follows the wait finds the session, once.
        let run = start(&client, own(), job(), LIMIT);
        let (id, model, _, sent) = asked(&mut guest).await;
        assert_eq!(model, own());
        assert_eq!(sent, job());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
    }

    // The client as the app starts it: the session on a thread and a
    // runtime of the client's own, whoever waits on the app's. On the real
    // clock, as that thread has no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_is_waited_for_by_a_caller_on_another_runtime() {
        let (dial, mut arrivals) = MemoryDial::new();
        dial.line().unreachable(true);
        let client = ServerClient::start(dial.clone());
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        // Longer than the app waits, so that a busy machine has the time.
        let waited = waiting(&client, Duration::from_secs(60));
        tokio::time::sleep(Duration::from_millis(300)).await;
        dial.new_line();
        let reached = tokio::time::timeout(
            Duration::from_secs(30),
            arrivals.accept_offering(offer(), llm_offer()),
        )
        .await;
        let Ok(_guest) = reached else {
            panic!("the link didn't dial again while someone waited for a session");
        };
        assert_eq!(waited.await.unwrap(), the_offer());
    }

    #[tokio::test(start_paused = true)]
    async fn the_hello_of_a_server_without_post_processing_reads_as_one_that_does_none() {
        // A server of before the post-processing: its hello has no such
        // field.
        let (client, _dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        let mut guest = arrivals.accept_silent().await;
        guest.say_text(
            r#"{"type":"hello","protocol":1,"server":"altserver","version":"0.9.5","models":[],"limits":{}}"#,
        );
        until("the session", || open(&client)).await;
        let offer = ServerPostProcess::offer(&client).expect("a session is open");
        assert_eq!(offer.server, "altserver");
        assert!(offer.post_process.is_empty());
        assert_eq!(offer.post_process, PostProcessOffer::default());
        assert!(!offer.post_process.takes(&own()));
        assert!(!offer.post_process.takes(&forwarded()));
    }

    #[tokio::test(start_paused = true)]
    async fn the_settings_name_the_servers_own_models_and_the_providers_it_hands_on_to() {
        let (client, dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let state = client.settings_state();
        assert_eq!(state.post_process_models, vec![LLM.to_string()]);
        assert_eq!(
            state.post_process_forwards,
            vec!["anthropic".to_string(), "openai".to_string()]
        );
        // Without a session both are empty.
        dial.line().unreachable(true);
        guest.close();
        until("the loss", || !open(&client)).await;
        let state = client.settings_state();
        assert_eq!(state.post_process_models, Vec::<String>::new());
        assert_eq!(state.post_process_forwards, Vec::<String>::new());
    }

    // ---- A job ----

    #[tokio::test(start_paused = true)]
    async fn a_job_goes_to_the_server_once_and_its_result_comes_back() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, own(), job(), LIMIT);
        let (id, model, requires, sent) = asked(&mut guest).await;
        assert_eq!(model, own());
        assert_eq!(sent, job());
        // A job that says no way at OpenRouter requires nothing of a
        // server, whatever this build's servers know: it reads as it did.
        assert_eq!(requires, Vec::<String>::new());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
        // Nothing more was sent: no second copy, no cancel.
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_for_a_provider_carries_the_provider_its_model_and_the_key() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, forwarded(), job(), LIMIT);
        let (id, model, _, sent) = asked(&mut guest).await;
        assert_eq!(model, forwarded());
        let JobModel::Forwarded { api_key, .. } = &model else {
            panic!("a provider's model");
        };
        assert_eq!(api_key.expose(), "sk-ant-secret");
        assert_eq!(sent, job());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
    }

    // A job for OpenRouter says the way its request takes there (the data
    // policy with credit, the free models to fall back on, or a key entered
    // by hand), and requires a server that knows the way: one that doesn't
    // would skip it and hand the dictation on without.
    #[tokio::test(start_paused = true)]
    async fn a_job_for_openrouter_goes_out_with_its_way_and_requires_a_server_that_knows_it() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let free = OpenRouterWay::Free {
            models: vec!["particle-ai/particle-1:free".to_string()],
        };
        for way in [OpenRouterWay::Credit, free, OpenRouterWay::ByHand] {
            let run = start(&client, at_openrouter(), job_on(way.clone()), LIMIT);
            let (id, model, requires, sent) = asked(&mut guest).await;
            assert_eq!(model, at_openrouter());
            assert_eq!(sent.openrouter_way, Some(way.clone()), "{way:?}");
            assert_eq!(sent, job_on(way.clone()));
            assert_eq!(requires, vec![OPENROUTER_WAY.to_string()], "{way:?}");
            guest.say(done(id, "Heute ist ein schöner Tag."));
            assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
        }
    }

    // New app, old server: a server of a build before the way refuses the
    // job for what it requires. The job is lost to the server: it is not
    // sent again, and above all not without its way.
    #[tokio::test(start_paused = true)]
    async fn a_server_that_does_not_know_the_way_refuses_the_job_and_gets_no_other() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(
            &client,
            at_openrouter(),
            job_on(OpenRouterWay::Credit),
            LIMIT,
        );
        let (id, ..) = asked(&mut guest).await;
        guest.say(refused(id, ErrorCode::UnmetRequirement));
        let answer = run.await.unwrap();
        assert_eq!(
            answer,
            Err(ServerJobError::Refused(ErrorCode::UnmetRequirement))
        );
        // The server's own doing: the user's setting says what follows.
        assert!(answer.is_err_and(|error| error.is_the_servers()));
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_that_waits_for_its_model_goes_on_waiting() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        guest.say(ServerMessage::PostProcessQueued { id, position: 2 });
        guest.say(ServerMessage::PostProcessQueued { id, position: 1 });
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(!run.is_finished(), "its place in the queue is no answer");
        assert_eq!(guest.so_far(), Vec::new());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_that_ran_and_failed_says_why() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        for (reason, status, expected) in [
            (
                Some(JobFailure::KeyRefused),
                None,
                FailureReason::KeyRefused,
            ),
            (
                Some(JobFailure::Status),
                Some(503),
                FailureReason::Status(503),
            ),
            (Some(JobFailure::Timeout), None, FailureReason::Timeout),
            (
                Some(JobFailure::ImplausibleReply),
                None,
                FailureReason::ImplausibleReply,
            ),
            // An error's own text stayed on the server.
            (Some(JobFailure::Other), None, FailureReason::Unknown),
            // Without a reason nothing is known, whatever status comes.
            (None, None, FailureReason::Unknown),
            (None, Some(503), FailureReason::Unknown),
        ] {
            let run = start(&client, own(), job(), LIMIT);
            let (id, ..) = asked(&mut guest).await;
            guest.say(ServerMessage::PostProcessFailed {
                id,
                code: ErrorCode::PostProcessFailed,
                reason,
                status,
                answer: None,
            });
            assert_eq!(
                run.await.unwrap(),
                Err(ServerJobError::Failed(expected)),
                "{reason:?} {status:?}"
            );
        }
        // A job that failed is neither sent again nor cancelled.
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_the_server_s_model_gave_that_could_not_be_used_comes_back() {
        const CAME: &str = r#"{"parts":["Ich schicke dir","den Vertrag"]}"#;
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        guest.say(ServerMessage::PostProcessFailed {
            id,
            code: ErrorCode::PostProcessFailed,
            reason: Some(JobFailure::ImplausibleReply),
            status: None,
            answer: Some(UnusableAnswer::new(CAME)),
        });
        assert_eq!(
            run.await.unwrap(),
            Err(ServerJobError::Unusable {
                reason: FailureReason::ImplausibleReply,
                answer: UnusableAnswer::new(CAME),
            })
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_the_server_does_not_take_says_the_servers_code() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        for code in [
            ErrorCode::UnknownModel,
            ErrorCode::NotForwarded,
            ErrorCode::QueueFull,
            ErrorCode::RequestTooLarge,
            ErrorCode::UnmetRequirement,
            ErrorCode::EngineFailed,
            ErrorCode::Unknown,
        ] {
            let run = start(&client, own(), job(), LIMIT);
            let (id, ..) = asked(&mut guest).await;
            guest.say(refused(id, code));
            assert_eq!(
                run.await.unwrap(),
                Err(ServerJobError::Refused(code)),
                "{code:?}"
            );
        }
        // A reason beside another code than "it ran and failed" is none.
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        guest.say(ServerMessage::PostProcessFailed {
            id,
            code: ErrorCode::QueueFull,
            reason: Some(JobFailure::KeyRefused),
            status: Some(401),
            answer: None,
        });
        assert_eq!(
            run.await.unwrap(),
            Err(ServerJobError::Refused(ErrorCode::QueueFull))
        );
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_with_the_jobs_number_refuses_the_job() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        for code in [
            ErrorCode::TooManyOperations,
            ErrorCode::DuplicateOperation,
            ErrorCode::BadMessage,
        ] {
            let run = start(&client, own(), job(), LIMIT);
            let (id, ..) = asked(&mut guest).await;
            // An error without a number, or with another one, is none of
            // this job's.
            guest.say(ServerMessage::Error {
                code: ErrorCode::BadMessage,
                id: None,
            });
            guest.say(ServerMessage::Error {
                code: ErrorCode::UnknownOperation,
                id: Some(id + 1000),
            });
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(!run.is_finished());
            guest.say(ServerMessage::Error { code, id: Some(id) });
            assert_eq!(
                run.await.unwrap(),
                Err(ServerJobError::Refused(code)),
                "{code:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_session_a_job_is_lost_at_once_and_nothing_goes_out() {
        // No server set.
        let (client, dial, mut arrivals) = client();
        let begun = Instant::now();
        assert_eq!(
            client.run(own(), job(), LIMIT).await,
            Err(ServerJobError::Lost { sent: false })
        );
        assert!(begun.elapsed() < Duration::from_millis(100));
        assert_eq!(dial.dials(), 0);
        // A server set that nothing answers at: a job waits for no session.
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        let begun = Instant::now();
        assert_eq!(
            client.run(own(), job(), LIMIT).await,
            Err(ServerJobError::Lost { sent: false })
        );
        assert!(begun.elapsed() < Duration::from_millis(100));
        // The session that opens later gets nothing of it.
        dial.new_line();
        let mut guest = arrivals.accept_offering(offer(), llm_offer()).await;
        until("the session", || open(&client)).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    // A post-processing looks, sees a session open, and hands its job to
    // the link. If the session went in between, the link has none when it
    // takes the job: it says that nothing went out, and History keeps that.

    /// Hands the link a job, as `post_process` does once it saw a session
    /// open, and the link's answer; `None`: the link dropped the reply.
    async fn handed_a_job(client: &ServerClient) -> Option<JobAnswer> {
        let (reply, answer) = oneshot::channel();
        let _ = client.0.commands.send(Command::PostProcess {
            id: client.next_id(),
            message: "{}".to_string(),
            reply,
        });
        answer.await.ok()
    }

    fn not_sent() -> JobAnswer {
        Err(ServerJobError::Lost { sent: false })
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_without_a_session_says_that_a_job_was_not_sent() {
        {
            // No server is set.
            let (client, _dial, _arrivals) = client();
            assert_eq!(handed_a_job(&client).await, Some(not_sent()));
        }
        {
            // A server nothing answers at: between two attempts.
            let (client, dial, _arrivals) = client();
            dial.line().unreachable(true);
            client.set_target(target("ws://server.test:8443"));
            until("the first attempt failed", || {
                matches!(client.state(), LinkState::Down(_))
            })
            .await;
            assert_eq!(handed_a_job(&client).await, Some(not_sent()));
        }
        {
            // A server whose hello doesn't come: while the link dials.
            let (client, dial, _arrivals) = client();
            dial.line().stall();
            client.set_target(target("ws://server.test:8443"));
            until("the dial", || dial.dials() >= 1).await;
            assert!(matches!(client.state(), LinkState::Connecting));
            assert_eq!(handed_a_job(&client).await, Some(not_sent()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_the_link_took_without_a_session_is_lost_unsent() {
        // The session is open when the job looks and gone when the link
        // takes the job.
        let (client, mut link) = by_hand(LinkState::Connected(hello(llm_offer())));
        let run = start(&client, own(), job(), LIMIT);
        let Some(Command::PostProcess { reply, .. }) = link.taken.recv().await else {
            panic!("the job is handed to the link");
        };
        let _ = reply.send(not_sent());
        assert_eq!(run.await.unwrap(), not_sent());
        // No session had it: there is nothing to have a server drop.
        assert!(link.taken.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_whose_link_is_gone_is_lost_unsent() {
        // The link's task ended while its last word was a session: nothing
        // takes the job.
        let (client, link) = by_hand(LinkState::Connected(hello(llm_offer())));
        drop(link.taken);
        assert_eq!(client.run(own(), job(), LIMIT).await, not_sent());
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_whose_session_ends_before_its_answer_is_lost_and_never_sent_again() {
        let (client, dial, mut arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, forwarded(), job(), LIMIT);
        asked(&mut guest).await;
        // The server ends before it answers, and is back at once.
        guest.close();
        let closed = Instant::now();
        // It had gone out: the server asked for it above.
        assert_eq!(run.await.unwrap(), Err(ServerJobError::Lost { sent: true }));
        assert!(closed.elapsed() < Duration::from_secs(1));
        let mut again = arrivals.accept_offering(offer(), llm_offer()).await;
        until("the new session", || open(&client) && dial.dials() == 2).await;
        // Neither the job a second time nor a cancel for a number the new
        // session never saw.
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(again.so_far(), Vec::new());
        // The next job is a new one, in the new session.
        let run = start(&client, own(), only("und weiter"), LIMIT);
        let (id, _, _, sent) = asked(&mut again).await;
        assert_eq!(sent, only("und weiter"));
        again.say(done(id, "Und weiter."));
        assert_eq!(run.await.unwrap(), Ok(result("Und weiter.")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_whose_connection_dies_is_lost_two_seconds_later() {
        let (client, dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, own(), job(), LIMIT);
        asked(&mut guest).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        // The network drops: nothing passes, nothing closes.
        dial.line().stall();
        let dropped = Instant::now();
        assert_eq!(run.await.unwrap(), Err(ServerJobError::Lost { sent: true }));
        let took = dropped.elapsed();
        assert!(
            took >= Duration::from_secs(2) && took <= Duration::from_secs(3),
            "{took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_without_an_answer_in_its_time_times_out_and_is_dropped_at_the_server() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let begun = Instant::now();
        let run = start(&client, own(), job(), Duration::from_secs(5));
        let (id, ..) = asked(&mut guest).await;
        // The server is there (it answers the signs of life) and says
        // nothing of the job.
        assert_eq!(run.await.unwrap(), Err(ServerJobError::TimedOut));
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(5) && took <= Duration::from_millis(5500),
            "{took:?}"
        );
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
        // An answer that comes late reaches nobody, and the session goes on.
        guest.say(done(id, "Zu spät."));
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(open(&client));
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_caller_that_stops_waiting_drops_the_job_at_the_server() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        // A future nobody ever waited on sent nothing.
        drop(client.run(own(), job(), LIMIT));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(guest.so_far(), Vec::new());

        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        run.abort();
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
        // Once, and the session goes on.
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(guest.so_far(), Vec::new());
        assert!(open(&client));
    }

    #[tokio::test(start_paused = true)]
    async fn two_jobs_at_once_each_get_their_own_answer() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let first = start(&client, own(), only("eins"), LIMIT);
        let (one, _, _, one_job) = asked(&mut guest).await;
        let second = start(&client, forwarded(), only("zwei"), LIMIT);
        let (two, two_model, _, two_job) = asked(&mut guest).await;
        assert_ne!(one, two);
        assert_eq!(one_job, only("eins"));
        assert_eq!(two_job, only("zwei"));
        assert_eq!(two_model, forwarded());
        // The second is answered first.
        guest.say(done(two, "Zwei."));
        assert_eq!(second.await.unwrap(), Ok(result("Zwei.")));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!first.is_finished());
        guest.say(refused(one, ErrorCode::QueueFull));
        assert_eq!(
            first.await.unwrap(),
            Err(ServerJobError::Refused(ErrorCode::QueueFull))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_a_stream_and_a_run_take_their_numbers_from_one_count() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let stream = client
            .streams(PREVIEW)
            .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
            .expect("a stream");
        let Said::Text(ClientMessage::StreamBegin { id: shown, .. }) = guest.next().await else {
            panic!("the stream begins first");
        };
        let job = start(&client, own(), only("eins"), LIMIT);
        let (asked_for, ..) = asked(&mut guest).await;
        let runs: ServerRuns = client.runs();
        let cancels = runs.cancels();
        let run = tokio::spawn(async move {
            runs.run_with("parakeet-ultra", &[0.25; 160], None, LIMIT, cancels)
                .await
        });
        let Said::Text(ClientMessage::Run { id: ran, .. }) = guest.next().await else {
            panic!("the run is asked for");
        };
        assert!(
            shown != asked_for && asked_for != ran && shown != ran,
            "{shown} {asked_for} {ran}"
        );
        job.abort();
        run.abort();
        drop(stream);
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_that_waits_counts_as_active_and_the_session_stays_open_for_its_answer() {
        let (client, dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        // The model takes ten seconds, five times what a silent connection
        // may take. The server says nothing of the job and answers the signs
        // of life, which come twice a second as during a recording.
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(10)).await;
        let waiting = guest.pings() - before;
        assert!((18..=22).contains(&waiting), "{waiting} in ten seconds");
        assert!(open(&client));
        assert_eq!(dial.dials(), 1, "the session was never given up");
        assert!(!run.is_finished());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
        // Answered, the session is idle again.
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let idle = guest.pings() - before;
        assert!((11..=13).contains(&idle), "{idle} in a minute");
        assert_eq!(dial.dials(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_job_larger_than_the_server_takes_is_refused_here_and_never_sent() {
        let small = PostProcessOffer {
            request_bytes: 2048,
            ..llm_offer()
        };
        let (client, _dial, _arrivals, mut guest) = connected_offering(small).await;
        // 1500 characters, 3000 bytes: the server counts bytes.
        let large = only(&"ä".repeat(1500));
        let begun = Instant::now();
        // Not sent, which is not the server's refusal of a job it got:
        // History keeps the difference.
        assert_eq!(
            client.run(own(), large, LIMIT).await,
            Err(ServerJobError::NotSent(ErrorCode::RequestTooLarge))
        );
        assert!(begun.elapsed() < Duration::from_millis(100));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(guest.so_far(), Vec::new());
        // One that fits goes out.
        let fits = only(&"a".repeat(1500));
        let run = start(&client, own(), fits.clone(), LIMIT);
        let (id, _, _, sent) = asked(&mut guest).await;
        assert_eq!(sent, fits);
        guest.say(done(id, "Passt."));
        assert_eq!(run.await.unwrap(), Ok(result("Passt.")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_names_no_limit_gets_a_job_of_any_size() {
        let unlimited = PostProcessOffer {
            request_bytes: 0,
            ..llm_offer()
        };
        let (client, _dial, _arrivals, mut guest) = connected_offering(unlimited).await;
        let large = only(&"a".repeat(300_000));
        let run = start(&client, own(), large.clone(), LIMIT);
        let (id, _, _, sent) = asked(&mut guest).await;
        assert_eq!(sent, large);
        guest.say(done(id, "Lang."));
        assert_eq!(run.await.unwrap(), Ok(result("Lang.")));
    }

    #[test]
    fn a_message_is_too_large_one_byte_past_the_servers_limit_and_never_without_one() {
        let limit = |request_bytes| PostProcessOffer {
            request_bytes,
            ..llm_offer()
        };
        assert!(!too_large(2048, &limit(2048)));
        assert!(too_large(2049, &limit(2048)));
        assert!(!too_large(0, &limit(1)));
        assert!(!too_large(usize::MAX, &limit(0)));
    }

    // The client as the app starts it: the session on a thread and a
    // runtime of the client's own, whoever asks on the app's. On the real
    // clock, as that thread has no other.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_answer_and_the_time_limit_reach_a_caller_on_another_runtime() {
        let (dial, mut arrivals) = MemoryDial::new();
        let client = ServerClient::start(dial);
        client.set_target(target("ws://server.test:8443"));
        let mut guest = arrivals.accept_offering(offer(), llm_offer()).await;
        until("the session", || open(&client)).await;

        let run = start(&client, own(), job(), Duration::from_secs(60));
        let reached = tokio::time::timeout(Duration::from_secs(30), asked(&mut guest)).await;
        let Ok((id, ..)) = reached else {
            panic!("the server got no job within half a minute");
        };
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));

        // The time limit runs where the caller waits.
        let begun = std::time::Instant::now();
        let run = start(&client, own(), job(), Duration::from_millis(300));
        let reached = tokio::time::timeout(Duration::from_secs(30), asked(&mut guest)).await;
        let Ok((id, ..)) = reached else {
            panic!("the server got no job within half a minute");
        };
        assert_eq!(run.await.unwrap(), Err(ServerJobError::TimedOut));
        assert!(begun.elapsed() >= Duration::from_millis(300));
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
    }

    // ---- A warm-up ----

    #[tokio::test(start_paused = true)]
    async fn a_warm_up_goes_to_the_server_and_nobody_waits_for_its_answer() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        // The job as it will come, with no text yet.
        let ahead = Job {
            text: String::new(),
            ..job()
        };
        client.warm(own(), ahead.clone());
        let (id, model, requires, sent) = asked_to_warm(&mut guest).await;
        assert_eq!(model, own());
        assert_eq!(requires, Vec::<String>::new());
        assert_eq!(sent, ahead);
        guest.say(ServerMessage::PostProcessWarmed { id, ms: 800 });
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(guest.so_far(), Vec::new());
        assert!(open(&client));

        // A warm-up the server doesn't take changes nothing either.
        client.warm(forwarded(), ahead);
        let (id, model, ..) = asked_to_warm(&mut guest).await;
        assert_eq!(model, forwarded());
        guest.say(refused(id, ErrorCode::QueueFull));
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(guest.so_far(), Vec::new());
        assert!(open(&client));
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_session_a_warm_up_does_nothing() {
        let (client, dial, mut arrivals) = client();
        client.warm(own(), job());
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(dial.dials(), 0);
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("the first attempt", || dial.dials() >= 1).await;
        client.warm(own(), job());
        // The session that opens later gets nothing of it.
        dial.new_line();
        let mut guest = arrivals.accept_offering(offer(), llm_offer()).await;
        until("the session", || open(&client)).await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_warm_up_keeps_no_session_awake() {
        let (client, dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        client.warm(own(), job());
        asked_to_warm(&mut guest).await;
        // The server hasn't answered it, and the signs of life stay those
        // of an idle session.
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let idle = guest.pings() - before;
        assert!((11..=13).contains(&idle), "{idle} in a minute");
        assert!(open(&client));
        assert_eq!(dial.dials(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_warm_ups_answer_is_none_of_a_jobs() {
        let (client, _dial, _arrivals, mut guest) = connected_offering(llm_offer()).await;
        client.warm(own(), job());
        let (warming, ..) = asked_to_warm(&mut guest).await;
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        assert_ne!(warming, id);
        guest.say(refused(warming, ErrorCode::QueueFull));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!run.is_finished());
        guest.say(done(id, "Heute ist ein schöner Tag."));
        assert_eq!(run.await.unwrap(), Ok(result("Heute ist ein schöner Tag.")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_warm_up_larger_than_the_server_takes_is_not_sent() {
        let small = PostProcessOffer {
            request_bytes: 2048,
            ..llm_offer()
        };
        let (client, _dial, _arrivals, mut guest) = connected_offering(small).await;
        client.warm(
            own(),
            Job {
                known_terms: vec!["ä".repeat(1500)],
                ..Job::default()
            },
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(guest.so_far(), Vec::new());
        // One that fits goes out.
        client.warm(own(), Job::default());
        asked_to_warm(&mut guest).await;
    }

    // ---- What a session keeps of them ----

    #[test]
    fn a_warm_ups_answer_frees_its_number() {
        let mut pending = Pending::default();
        pending.warming(7);
        pending.warming(8);
        pending.warming(9);
        assert_eq!(pending.warm_ups(), 3);
        assert!(!pending.waiting(), "a warm-up keeps no session awake");
        pending.warmed(7, 800);
        assert_eq!(pending.warm_ups(), 2);
        pending.failed(8, ErrorCode::QueueFull, None, None, None);
        assert_eq!(pending.warm_ups(), 1);
        pending.refused(9, ErrorCode::DuplicateOperation);
        assert_eq!(pending.warm_ups(), 0);
        // An answer for a number that is none of a warm-up's changes
        // nothing, and nobody ever has the server drop a warm-up.
        pending.warming(10);
        pending.warmed(7, 800);
        pending.failed(3, ErrorCode::QueueFull, None, None, None);
        assert!(!pending.dropped(10));
        assert_eq!(pending.warm_ups(), 1);
    }

    #[test]
    fn a_job_waits_until_its_answer_or_until_nobody_waits_for_it() {
        let mut pending = Pending::default();
        assert!(!pending.waiting());
        let (reply, mut answer) = oneshot::channel();
        pending.sent(4, reply);
        assert!(pending.waiting());
        pending.queued(4, 2);
        assert!(pending.waiting());
        assert!(answer.try_recv().is_err(), "no answer yet");
        // Whoever asked gave up: the server is to be told, once.
        assert!(pending.dropped(4));
        assert!(!pending.dropped(4));
        assert!(!pending.waiting());

        // An answered job is not dropped at the server.
        let (reply, mut answer) = oneshot::channel();
        pending.sent(5, reply);
        pending.done(5, result("Fertig."));
        assert_eq!(answer.try_recv().ok(), Some(Ok(result("Fertig."))));
        assert!(!pending.waiting());
        assert!(!pending.dropped(5));

        // Two wait; one answer leaves the other waiting.
        let (reply, mut first) = oneshot::channel();
        pending.sent(6, reply);
        let (reply, mut second) = oneshot::channel();
        pending.sent(7, reply);
        pending.failed(
            7,
            ErrorCode::PostProcessFailed,
            Some(JobFailure::NoCredit),
            None,
            None,
        );
        assert_eq!(
            second.try_recv().ok(),
            Some(Err(ServerJobError::Failed(FailureReason::NoCredit)))
        );
        assert!(pending.waiting());
        pending.refused(6, ErrorCode::TooManyOperations);
        assert_eq!(
            first.try_recv().ok(),
            Some(Err(ServerJobError::Refused(ErrorCode::TooManyOperations)))
        );
        assert!(!pending.waiting());
    }

    #[test]
    fn a_session_that_ends_leaves_whoever_waits_without_an_answer() {
        let mut pending = Pending::default();
        let (reply, mut answer) = oneshot::channel();
        pending.sent(4, reply);
        drop(pending);
        assert!(
            matches!(answer.try_recv(), Err(oneshot::error::TryRecvError::Closed)),
            "the reply went with the session"
        );
    }

    // ---- The log ----

    #[test]
    fn the_log_names_a_models_kind_and_id_and_never_a_key_or_a_providers_model() {
        assert_eq!(in_log(&own()), format!("own model {LLM}"));
        let named = in_log(&forwarded());
        assert_eq!(named, "handed on to anthropic");
        assert!(!named.contains("sk-ant-secret"), "{named}");
        assert!(!named.contains("claude-haiku-5-5"), "{named}");
    }

    // Whether the server takes a model is the core's rule to ask
    // (`post_process_place::place`), before it hands a job over. The client
    // decides nothing: what it is handed goes out, and the server says no.
    #[tokio::test(start_paused = true)]
    async fn a_job_the_offer_does_not_name_goes_out_all_the_same_and_the_server_says_no() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        assert_eq!(
            ServerPostProcess::offer(&client).map(|offer| offer.post_process),
            Some(PostProcessOffer::default())
        );
        let run = start(&client, own(), job(), LIMIT);
        let (id, ..) = asked(&mut guest).await;
        guest.say(refused(id, ErrorCode::UnknownModel));
        assert_eq!(
            run.await.unwrap(),
            Err(ServerJobError::Refused(ErrorCode::UnknownModel))
        );
    }
}

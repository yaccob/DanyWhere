//! DanyWhere: a dictation's post-processing through a Sharplight server
//! (user, 2026-12-11, 225 b), as through a DanyWhere server
//! (`actions/on_server.rs`, `danywhere_core::post_process_place`).
//!
//! [`SharplightPostProcess`] is the app's link to a Sharplight server as the
//! core's port `ServerPostProcess`: what the server offers is its chat
//! models, as its model list names them
//! (`danywhere_core::sharplight_server::post_process_offer_of`); a job runs
//! through the flow of `danywhere-llm` against the server's
//! `/chat/completions`, with the key the user pasted or a token the sign-in
//! gives for that request, never with a provider's key of the profile's. A
//! Sharplight server hands nothing on to a provider, and has no warm-up.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::post_process_job::{Job, JobDone, JobModel, JobRequest};
use danywhere_core::post_process_place::{ServerJobError, ServerOffer, ServerPostProcess};
use danywhere_core::server_protocol::ErrorCode;
use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
use danywhere_core::sharplight_server;
use danywhere_llm::client::{self, ReasoningRequest};
use danywhere_llm::flow::{self, Answer, AnswerForm, AskError, Outcome};
use danywhere_transcription::sharplight_client::{
    BearerFault, ChatAccess, ChatAccessFault, SharplightClient,
};

/// The app's link to a Sharplight server, as the core's post-processing
/// asks a server.
#[derive(Clone)]
pub struct SharplightPostProcess(pub SharplightClient);

impl ServerPostProcess for SharplightPostProcess {
    fn offer(&self) -> Option<ServerOffer> {
        self.0.post_process_offer()
    }

    fn offer_within(
        &self,
        wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>> {
        Box::pin(self.0.post_process_offer_within(wait))
    }

    fn run(
        &self,
        model: JobModel,
        job: Job,
        limit: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
        let access = self.0.chat_access();
        Box::pin(async move {
            match access.await {
                Ok(access) => run_at(&access, &model, &job, limit).await,
                Err(fault) => Err(access_fault(fault)),
            }
        })
    }

    /// A Sharplight server has no warm-up of its own, and a request to read
    /// ahead would take one of the requests a person may have running at
    /// once, beside the recording's live words: nothing is sent.
    fn warm(&self, _model: JobModel, _job: Job) {}
}

/// What it is when no request can go to the server for `fault`: nothing
/// left this computer.
fn access_fault(fault: ChatAccessFault) -> ServerJobError {
    match fault {
        ChatAccessFault::NoServer | ChatAccessFault::SignIn(BearerFault::Unreachable) => {
            ServerJobError::Lost { sent: false }
        }
        ChatAccessFault::SignIn(BearerFault::Busy) => ServerJobError::NotSent(ErrorCode::QueueFull),
        ChatAccessFault::SignIn(
            BearerFault::NotUnlocked | BearerFault::Expired | BearerFault::Misconfigured,
        ) => ServerJobError::NotSent(ErrorCode::Unknown),
    }
}

/// The id the providers' client and the flow know the server by: no
/// provider of the factory's, so no provider's rules apply to it.
const PROVIDER_ID: &str = "sharplight";

/// Runs `job` for `model` at the server `access` names, `limit` at most:
/// through the flow, with the schema first, as a DanyWhere server runs its
/// own model. A model to hand on to a provider goes nowhere: a Sharplight
/// server hands nothing on.
async fn run_at(
    access: &ChatAccess,
    model: &JobModel,
    job: &Job,
    limit: Duration,
) -> Result<JobDone, ServerJobError> {
    let JobModel::Own { id } = model else {
        return Err(ServerJobError::NotSent(ErrorCode::NotForwarded));
    };
    let provider = PostProcessProvider {
        id: PROVIDER_ID.to_string(),
        label: "Sharplight".to_string(),
        base_url: access.base.clone(),
        allow_base_url_edit: false,
        models_endpoint: None,
        supports_structured_output: true,
        api_format: PostProcessApiFormat::OpenAi,
    };
    let chat = ServerChat {
        provider: &provider,
        model: id,
        bearer: access.bearer.clone().unwrap_or_default(),
        fault: Mutex::new(None),
    };
    let started = Instant::now();
    let outcome = match tokio::time::timeout(limit, flow::run_job(job, &chat)).await {
        Ok(outcome) => outcome,
        Err(_) => return Err(ServerJobError::TimedOut),
    };
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match outcome {
        Outcome::Done(done) => Ok(JobDone {
            text: done.text,
            request: JobRequest {
                system: done.request.system,
                user: done.request.user,
            },
            prompt: done.prompt,
            effort_refused: done.effort_refused,
            waited_ms: 0,
            ms,
        }),
        Outcome::Failed(reason) => Err(chat
            .fault
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or(ServerJobError::Failed(reason))),
        Outcome::TimedOut(_) => Err(ServerJobError::TimedOut),
        // No text and no instruction: the app sends no job for such a
        // dictation; asked all the same, nothing came of it.
        Outcome::Skipped => Err(ServerJobError::Failed(FailureReason::EmptyReply)),
    }
}

/// The server's chat model as the flow asks it, through the providers'
/// client. A failure that is the server's doing
/// (`sharplight_server::server_fault`) is kept, and ends the job: the same
/// request as one message would meet the same server.
struct ServerChat<'a> {
    provider: &'a PostProcessProvider,
    model: &'a str,
    bearer: String,
    fault: Mutex<Option<ServerJobError>>,
}

impl ServerChat<'_> {
    fn reasoning(answer_limit: Option<u64>) -> ReasoningRequest {
        ReasoningRequest {
            disable_by_default: false,
            effort: None,
            extra_fields: serde_json::Map::new(),
            answer_limit,
        }
    }

    /// Why a request failed with `error`, for the flow; a fault of the
    /// server's is kept for the job's answer. Neither says the server's
    /// words.
    fn failed(&self, error: &str) -> AskError {
        let reason = classify_provider_error(PROVIDER_ID, error, !self.bearer.is_empty());
        match sharplight_server::server_fault(error) {
            Some(fault) => {
                // The fault alone: the server's answer may repeat the
                // dictation.
                log::warn!("The Sharplight server didn't post-process ({fault:?})");
                *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = Some(fault);
                AskError::Final(reason)
            }
            None => AskError::Failed(reason),
        }
    }
}

impl flow::Model for ServerChat<'_> {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    fn structured(&self) -> bool {
        self.provider.supports_structured_output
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
            self.bearer.clone(),
            self.model,
            user,
            Some(system),
            Some(schema),
            &Self::reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Json,
            }),
            Err(error) => Err(self.failed(&error)),
        }
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        match client::send_chat_completion(
            self.provider,
            self.bearer.clone(),
            self.model,
            message,
            &Self::reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Text,
            }),
            Err(error) => Err(self.failed(&error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::post_process_job::JobPrompt;
    use danywhere_core::runtime::block_on;
    use danywhere_llm::http_stub::{HttpStub, Reply};

    const TOKEN: &str = "slt_token_1";

    fn gemma() -> JobModel {
        JobModel::Own {
            id: "gemma-4-12b".to_string(),
        }
    }

    fn job() -> Job {
        Job {
            text: "heute ist ein schöner tag".to_string(),
            prompts: vec![JobPrompt {
                name: "Punctuation".to_string(),
                text: "Fix the punctuation and capitalization.".to_string(),
            }],
            ..Job::default()
        }
    }

    fn access_to(stub: &HttpStub) -> ChatAccess {
        ChatAccess {
            base: stub.base_url(),
            bearer: Some(TOKEN.to_string()),
        }
    }

    const LIMIT: Duration = Duration::from_secs(10);

    #[test]
    fn a_dictation_goes_to_the_servers_chat_with_its_model_and_token_and_its_text_comes_back() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::transcription("Heute ist ein schöner Tag."));
        let done = block_on(run_at(&access_to(&stub), &gemma(), &job(), LIMIT)).unwrap();
        assert_eq!(done.text, "Heute ist ein schöner Tag.");
        // The request as it went out, for History's step.
        assert!(done.request.user.contains("heute ist ein schöner tag"));
        assert!(done
            .request
            .system
            .as_deref()
            .unwrap_or_default()
            .contains("Fix the punctuation and capitalization."));

        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].method, "POST");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        let body = asked[0].json();
        assert_eq!(body["model"], "gemma-4-12b");
        // With the schema, as a DanyWhere server asks its own model.
        assert_eq!(body["response_format"]["type"], "json_schema");
    }

    #[test]
    fn a_server_that_refuses_or_fails_is_the_servers_doing_and_is_asked_once() {
        for (status, code) in [
            (401, ErrorCode::Unknown),
            (403, ErrorCode::Unknown),
            (429, ErrorCode::QueueFull),
            (503, ErrorCode::EngineFailed),
        ] {
            let stub = HttpStub::start();
            stub.exchange().reply(Reply::status(
                status,
                r#"{"error":{"message":"nope","code":"x"}}"#,
            ));
            let answer = block_on(run_at(&access_to(&stub), &gemma(), &job(), LIMIT));
            assert_eq!(answer, Err(ServerJobError::Refused(code)), "{status}");
            // Not asked again as one message: the server's answer stands.
            assert_eq!(stub.exchange().asked().len(), 1, "{status}");
        }
    }

    #[test]
    fn a_server_that_isnt_reached_got_nothing() {
        let access = ChatAccess {
            base: "http://127.0.0.1:9/v1".to_string(),
            bearer: Some(TOKEN.to_string()),
        };
        assert_eq!(
            block_on(run_at(&access, &gemma(), &job(), LIMIT)),
            Err(ServerJobError::Lost { sent: false })
        );
    }

    #[test]
    fn an_empty_answer_is_a_failed_post_processing() {
        let stub = HttpStub::start();
        for _ in 0..2 {
            stub.exchange().reply(Reply::completion(""));
        }
        assert_eq!(
            block_on(run_at(&access_to(&stub), &gemma(), &job(), LIMIT)),
            Err(ServerJobError::Failed(FailureReason::EmptyReply))
        );
    }

    #[test]
    fn a_server_slower_than_the_limit_ran_out_of_time() {
        let stub = HttpStub::start();
        stub.exchange().reply(
            Reply::transcription("Heute ist ein schöner Tag.").after(Duration::from_secs(3)),
        );
        assert_eq!(
            block_on(run_at(
                &access_to(&stub),
                &gemma(),
                &job(),
                Duration::from_millis(300)
            )),
            Err(ServerJobError::TimedOut)
        );
    }

    #[test]
    fn nothing_is_handed_on_to_a_provider() {
        let stub = HttpStub::start();
        let forwarded = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude".to_string(),
            api_key: danywhere_core::settings::Secret::new("sk-key"),
        };
        assert_eq!(
            block_on(run_at(&access_to(&stub), &forwarded, &job(), LIMIT)),
            Err(ServerJobError::NotSent(ErrorCode::NotForwarded))
        );
        assert!(stub.exchange().asked().is_empty());
    }

    #[test]
    fn without_a_server_or_a_token_nothing_leaves_this_computer() {
        assert_eq!(
            access_fault(ChatAccessFault::NoServer),
            ServerJobError::Lost { sent: false }
        );
        assert_eq!(
            access_fault(ChatAccessFault::SignIn(BearerFault::Unreachable)),
            ServerJobError::Lost { sent: false }
        );
        assert_eq!(
            access_fault(ChatAccessFault::SignIn(BearerFault::Busy)),
            ServerJobError::NotSent(ErrorCode::QueueFull)
        );
        for fault in [
            BearerFault::NotUnlocked,
            BearerFault::Expired,
            BearerFault::Misconfigured,
        ] {
            assert_eq!(
                access_fault(ChatAccessFault::SignIn(fault)),
                ServerJobError::NotSent(ErrorCode::Unknown),
                "{fault:?}"
            );
        }
        // Each is the server's doing: the user's setting says what follows.
        for fault in [
            ChatAccessFault::NoServer,
            ChatAccessFault::SignIn(BearerFault::NotUnlocked),
        ] {
            assert!(access_fault(fault).is_the_servers());
        }
    }
}

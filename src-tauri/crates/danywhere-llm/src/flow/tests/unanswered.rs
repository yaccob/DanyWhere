//! A provider that doesn't answer is waited for once: the request with the
//! schema is asked again as one message only where an answer came that the
//! one message may change ([`asks_again`]). Against the stub server, over
//! the providers' client, as the app and danywhere-server ask a provider.

use super::*;
use crate::client::{send_chat_completion, send_chat_completion_with_schema, ReasoningRequest};
use crate::http_stub::{HttpStub, Reply};
use danywhere_core::post_process_failure::classify_provider_error;
use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The time limit a profile has out of the box
/// (`llm_timeouts::default_post_process_timeout_secs`).
const PROFILE_LIMIT: Duration = Duration::from_secs(60);

/// A provider with structured output at `base_url`, asked through the
/// providers' client as `danywhere-server`'s `AskedProvider` and the app's
/// `ProfileModel` ask it, and counting the questions the flow puts.
struct Provider {
    provider: PostProcessProvider,
    questions: AtomicUsize,
}

impl Provider {
    fn at(base_url: &str) -> Self {
        Self {
            provider: PostProcessProvider {
                id: "custom".to_string(),
                label: "Custom".to_string(),
                base_url: base_url.to_string(),
                allow_base_url_edit: true,
                models_endpoint: None,
                supports_structured_output: true,
                api_format: PostProcessApiFormat::OpenAi,
            },
            questions: AtomicUsize::new(0),
        }
    }

    fn questions(&self) -> usize {
        self.questions.load(Ordering::SeqCst)
    }

    fn failed(&self, error: &str) -> AskError {
        AskError::Failed(classify_provider_error(&self.provider.id, error, true))
    }
}

impl Model for Provider {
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
        self.questions.fetch_add(1, Ordering::SeqCst);
        let reasoning = ReasoningRequest {
            answer_limit,
            ..ReasoningRequest::default()
        };
        match send_chat_completion_with_schema(
            &self.provider,
            "k3y".to_string(),
            "model",
            user,
            Some(system),
            Some(schema),
            &reasoning,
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
        self.questions.fetch_add(1, Ordering::SeqCst);
        let reasoning = ReasoningRequest {
            answer_limit,
            ..ReasoningRequest::default()
        };
        match send_chat_completion(
            &self.provider,
            "k3y".to_string(),
            "model",
            message,
            &reasoning,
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

/// A dictation under the profile's time limit.
fn limited() -> Request<'static> {
    Request {
        time_limit: Some(PROFILE_LIMIT),
        ..dictation(SPOKEN)
    }
}

/// [`run`] of [`limited`] with the waits after the connection skipped: the
/// clock stands still only once the connection stands on the client's side
/// too, which the first bytes `stub` hears over it say (the request, or
/// TLS's first message). Paused from the start, it jumps to the
/// connection's time-out wherever the connection isn't made yet when
/// nothing else is to do, and so it may where the stub has taken the
/// connection and the client hasn't seen it standing yet, as on a computer
/// under load.
async fn run_skipping_the_waits(stub: &HttpStub, model: &Provider) -> Outcome {
    let request = limited();
    let asked = run(&request, model);
    tokio::pin!(asked);
    let connected = async {
        while stub.exchange().heard() == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    tokio::select! {
        outcome = &mut asked => return outcome,
        () = connected => {}
    }
    tokio::time::pause();
    asked.await
}

/// The connections `stub` took once it has taken `at_least`, or after a
/// second at the most; its own threads take them, on the wall's clock.
fn connections(stub: &HttpStub, at_least: usize) -> usize {
    let began = std::time::Instant::now();
    while stub.exchange().connections() < at_least
        && began.elapsed() < std::time::Duration::from_secs(1)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // One more that may still be on its way would show by now.
    std::thread::sleep(std::time::Duration::from_millis(50));
    stub.exchange().connections()
}

/// (a) A provider that takes the connection and says nothing: over HTTPS
/// the connection's time-out (10 s, `transport::shared_client`) ends the
/// handshake, which counts as not reached. Asked once, and the person waits
/// those 10 s once, not twice.
#[tokio::test]
async fn a_provider_that_takes_the_connection_and_says_nothing_is_waited_for_once() {
    let stub = HttpStub::silent();
    let model = Provider::at(&stub.https_base_url());
    let began = tokio::time::Instant::now();
    let outcome = run_skipping_the_waits(&stub, &model).await;
    let took = began.elapsed();
    eprintln!(
        "silent over HTTPS: {outcome:?} after {took:?}, {} question(s)",
        model.questions()
    );
    assert_eq!(outcome, Outcome::Failed(FailureReason::Unreachable));
    assert_eq!(model.questions(), 1);
    assert_eq!(connections(&stub, 1), 1);
    assert!(took >= Duration::from_secs(10), "{took:?}");
    assert!(took < Duration::from_secs(11), "{took:?}");
}

/// (a) The same over plain HTTP: the request goes out and no answer comes,
/// until the profile's time limit ends the post-processing. Asked once,
/// within the limit.
#[tokio::test]
async fn a_provider_that_never_answers_ends_at_the_profile_s_limit() {
    let stub = HttpStub::silent();
    let model = Provider::at(&stub.base_url());
    let began = tokio::time::Instant::now();
    let outcome = run_skipping_the_waits(&stub, &model).await;
    let took = began.elapsed();
    eprintln!(
        "silent over HTTP: {outcome:?} after {took:?}, {} question(s)",
        model.questions()
    );
    assert_eq!(outcome, Outcome::TimedOut(PROFILE_LIMIT));
    assert_eq!(model.questions(), 1);
    assert_eq!(connections(&stub, 1), 1);
    assert!(took >= PROFILE_LIMIT, "{took:?}");
    assert!(took < PROFILE_LIMIT + Duration::from_secs(1), "{took:?}");
}

/// (b) An address where nothing listens refuses the connection: asked once.
#[tokio::test]
async fn a_refused_connection_is_asked_once() {
    let model = Provider::at(&format!("{}/v1", danywhere_core::test_ports::refused_url()));
    let began = std::time::Instant::now();
    let outcome = run(&limited(), &model).await;
    eprintln!(
        "refused: {outcome:?} after {:?}, {} question(s)",
        began.elapsed(),
        model.questions()
    );
    assert_eq!(outcome, Outcome::Failed(FailureReason::Unreachable));
    assert_eq!(model.questions(), 1);
}

/// (c) The schema refused with 400, the one message answered: asked again,
/// as before.
#[tokio::test]
async fn a_schema_refused_with_400_is_asked_again_as_one_message() {
    let stub = HttpStub::start();
    stub.exchange().reply(Reply::status(
        400,
        r#"{"error":{"message":"response_format is not supported"}}"#,
    ));
    stub.exchange().reply(Reply::completion(WRITTEN));
    let model = Provider::at(&stub.base_url());
    let outcome = run(&limited(), &model).await;
    assert_eq!(done(outcome).text, WRITTEN);
    assert_eq!(model.questions(), 2);
    let asked = stub.exchange().asked();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].json().get("response_format").is_some());
    assert!(asked[1].json().get("response_format").is_none());
}

/// (d) A short rate limit is waited for and sent once more by the client,
/// as before; the flow asked one question.
#[tokio::test]
async fn a_short_rate_limit_is_sent_once_more_as_before() {
    let stub = HttpStub::start();
    stub.exchange().reply(
        Reply::status(429, r#"{"error":{"message":"Rate limit reached"}}"#)
            .with_header("retry-after", "0"),
    );
    stub.exchange().reply(Reply::transcription(WRITTEN));
    let model = Provider::at(&stub.base_url());
    let outcome = run(&limited(), &model).await;
    assert_eq!(done(outcome).text, WRITTEN);
    assert_eq!(model.questions(), 1);
    assert_eq!(stub.exchange().asked().len(), 2);

    // Limited again: that is the post-processing's reason, and the one
    // message isn't tried.
    let stub = HttpStub::start();
    for _ in 0..2 {
        stub.exchange().reply(
            Reply::status(429, r#"{"error":{"message":"Rate limit reached"}}"#)
                .with_header("retry-after", "0"),
        );
    }
    let model = Provider::at(&stub.base_url());
    let outcome = run(&limited(), &model).await;
    assert_eq!(outcome, Outcome::Failed(FailureReason::RateLimited));
    assert_eq!(model.questions(), 1);
    assert_eq!(stub.exchange().asked().len(), 2);
}

/// (e) An answer that breaks off after half of it: the provider took the
/// request with its schema and was answering it, so the one message would
/// change nothing about the form, and asking again costs as long again.
/// Asked once; the dictation keeps its text.
#[tokio::test]
async fn an_answer_that_breaks_off_is_not_asked_again() {
    let stub = HttpStub::start();
    stub.exchange()
        .reply(Reply::transcription(WRITTEN).broken_off());
    stub.exchange().reply(Reply::completion(WRITTEN));
    let model = Provider::at(&stub.base_url());
    let outcome = run(&limited(), &model).await;
    eprintln!("broken off: {outcome:?}");
    assert!(
        matches!(outcome, Outcome::Failed(FailureReason::Other(_))),
        "{outcome:?}"
    );
    assert_eq!(model.questions(), 1);
    assert_eq!(stub.exchange().asked().len(), 1);
}

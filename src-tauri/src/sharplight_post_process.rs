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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::post_process_failure::{classify_provider_error, FailureReason};
use danywhere_core::post_process_job::{Job, JobDone, JobModel, JobRequest};
use danywhere_core::post_process_place::{
    ServerJobError, ServerOffer, ServerPostProcess, UnusableAnswer,
};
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
        let link = self.0.clone();
        let access = link.chat_access();
        Box::pin(async move {
            let mut access = access.await.map_err(access_fault)?;
            // The limit begins once the first token is there, as it did
            // before a refused token was renewed: only a renewal after a 401
            // lies within it.
            let ends = tokio::time::Instant::now() + limit;
            let mut renewed = false;
            loop {
                let left = ends.saturating_duration_since(tokio::time::Instant::now());
                let (asked, model, job) = (access.clone(), model.clone(), job.clone());
                // DanyWhere (user, 2026-12-12, 284 a): on the link's runtime
                // and over its connections, which its model list keeps open,
                // so a dictation after a pause pays no new TCP + TLS
                // handshake. Whoever stops waiting ends the request there
                // too.
                let ran = link
                    .on_link(async move { run_once(&asked, &model, &job, left).await })
                    .await
                    // The link's runtime went with the request: whether it
                    // reached the server is not known, so it may have.
                    .unwrap_or(Ran {
                        answer: Err(ServerJobError::Lost { sent: true }),
                        token_refused: false,
                    });
                if !ran.token_refused {
                    return ran.answer;
                }
                // A sign-in's token the server refused is renewed once and
                // the job asked again (`SharplightTarget::after_unauthorized`
                // decides, for every way alike); a key the person typed, a
                // second refusal or a renewal that fails leave the refusal
                // as it came: the server got the text and refused it.
                // Within the job's one time limit: a renewal that hangs
                // keeps the dictation no longer than its post-processing may.
                match tokio::time::timeout_at(ends, link.chat_refused(&access, renewed)).await {
                    Ok(Ok(Some(again))) => {
                        access = again;
                        renewed = true;
                    }
                    Ok(Ok(None) | Err(_)) | Err(_) => return ran.answer,
                }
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

/// The id the providers' client and the flow know the server by.
const PROVIDER_ID: &str = sharplight_server::POST_PROCESS_PROVIDER_ID;

/// [`run_once`]'s answer alone, for the tests.
#[cfg(test)]
async fn run_at(
    access: &ChatAccess,
    model: &JobModel,
    job: &Job,
    limit: Duration,
) -> Result<JobDone, ServerJobError> {
    run_once(access, model, job, limit).await.answer
}

/// What one run of a job at the server gave.
struct Ran {
    answer: Result<JobDone, ServerJobError>,
    /// Whether the server refused the request's token or key with 401.
    token_refused: bool,
}

/// [`run_with`], saying also whether the server refused the token or the
/// key with 401.
async fn run_once(access: &ChatAccess, model: &JobModel, job: &Job, limit: Duration) -> Ran {
    let token_refused = AtomicBool::new(false);
    let answer = run_with(access, model, job, limit, &token_refused).await;
    Ran {
        answer,
        token_refused: token_refused.into_inner(),
    }
}

/// Runs `job` for `model` at the server `access` names, `limit` at most:
/// through the flow, with the schema first, as a DanyWhere server runs its
/// own model, over the connections `access` gives. A model to hand on to a
/// provider goes nowhere: a Sharplight server hands nothing on. The answer
/// says nothing of the server's own times: a Sharplight server reports
/// none.
/// `token_refused` is set where the server refused the token or the key
/// with 401.
async fn run_with(
    access: &ChatAccess,
    model: &JobModel,
    job: &Job,
    limit: Duration,
    token_refused: &AtomicBool,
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
        came_back: Mutex::new(None),
        token_refused,
    };
    let asked = client::over_connections(access.connections.clone(), flow::run_job(job, &chat));
    let outcome = match tokio::time::timeout(limit, asked).await {
        Ok(outcome) => outcome,
        Err(_) => return Err(ServerJobError::TimedOut),
    };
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
            ms: 0,
        }),
        Outcome::Failed(reason) => {
            let fault = chat
                .fault
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner);
            let came_back = chat
                .came_back
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner);
            // DanyWhere: no text may be lost: what the model answered that
            // the flow refused goes back for History, as from a provider.
            Err(match (fault, came_back) {
                (Some(fault), _) => fault,
                (None, Some(answer)) => ServerJobError::Unusable {
                    reason,
                    answer: UnusableAnswer::new(&answer),
                },
                (None, None) => ServerJobError::Failed(reason),
            })
        }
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
    /// What the model answered that couldn't be used without losing text
    /// (`flow::Model::answer_unusable`), for History.
    came_back: Mutex<Option<String>>,
    /// Set when the server refused the token or the key with 401, not a
    /// page of something in between (`sharplight_server::refused_token`).
    token_refused: &'a AtomicBool,
}

impl ServerChat<'_> {
    fn reasoning(answer_limit: Option<u64>) -> ReasoningRequest {
        ReasoningRequest {
            disable_by_default: false,
            effort: None,
            extra_fields: serde_json::Map::new(),
            answer_limit,
            answer_bytes: 0,
            // No effort and nothing switched off: nothing to remember.
            effort_memory: Default::default(),
        }
    }

    /// Why a request failed with `error`, for the flow; a fault of the
    /// server's is kept for the job's answer. Neither says the server's
    /// words.
    fn failed(&self, error: &str) -> AskError {
        if sharplight_server::refused_token(error) {
            self.token_refused.store(true, Ordering::SeqCst);
        }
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

    fn answer_unusable(&self, answer: &str) {
        *self
            .came_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(answer.to_string());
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
    use danywhere_transcription::sharplight_client::SharplightTarget;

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
        ChatAccess::new(
            stub.base_url(),
            Some(TOKEN.to_string()),
            reqwest::Client::new(),
        )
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

    /// An hour of dictation: about 18 000 tokens, far past the 8192 the
    /// helper on this computer holds. The server keeps to the limit named.
    #[test]
    fn an_hour_of_dictation_comes_back_whole_from_a_server_that_keeps_to_the_limit() {
        let text = "Wir treffen uns am Nachmittag. ".repeat(1780);
        let text = text.trim_end().to_string();
        let answer = text.replace("Nachmittag", "Abend");
        let stub = HttpStub::start();
        let written = answer.clone();
        stub.exchange().answer_by(move |asked| {
            let limit = asked.json()["max_tokens"].as_u64().unwrap_or(1024) as usize;
            let whole = written.len().div_ceil(3) <= limit;
            let content = &written[..written.len().min(limit * 3)];
            let body = serde_json::json!({
                "choices": [{
                    "message": { "content": serde_json::json!({ "parts": [content] }).to_string() },
                    "finish_reason": if whole { "stop" } else { "length" },
                }],
            });
            Reply::status(200, body.to_string())
        });
        let job = Job { text, ..job() };
        let done = block_on(run_at(&access_to(&stub), &gemma(), &job, LIMIT));
        assert!(done.is_ok_and(|done| done.text == answer));
        assert_eq!(stub.exchange().asked().len(), 1);
    }

    /// The body of a spoken instruction alone, nothing dictated, collected
    /// or said before, as it goes out to the server's own model, byte for
    /// byte: the fields in their order, the schema with its name, `strict`
    /// and its keys in serde_json's alphabetical order (a Sharplight server
    /// writes the schema into the prompt, so the model reads that order),
    /// the answer limit, no field on reasoning, no stop words. A short
    /// prompt stands in for the person's.
    #[test]
    fn an_instruction_alone_goes_out_as_this_body() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::completion(r#"{"parts":[""]}"#));
        let job = Job {
            text: String::new(),
            instruction: Some("Übersetze das bitte auf Englisch.".to_string()),
            prompts: vec![JobPrompt {
                name: "Clean Up".to_string(),
                text: "Fix the punctuation and capitalization.".to_string(),
            }],
            request_id: Some("k3m9qa".to_string()),
            time_limit_ms: 30_000,
            ..Job::default()
        };
        let model = JobModel::Own {
            id: "gemma-4-26b-a4b".to_string(),
        };
        let _ = block_on(run_at(&access_to(&stub), &model, &job, LIMIT));
        let asked = stub.exchange().asked();
        let body = &asked[0].body;
        let expected = include_str!("sharplight_post_process/instruction_alone_body.json");
        assert_eq!(body, expected.trim_end(), "{body}");
    }

    /// The body `job` goes out with to the server's own model, with the
    /// schema (`structured`) or as one message, as a model without one is
    /// asked.
    fn body_of(job: &Job, structured: bool) -> String {
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion(if structured {
            r#"{"parts":[""]}"#
        } else {
            ""
        }));
        let access = access_to(&stub);
        let provider = PostProcessProvider {
            id: PROVIDER_ID.to_string(),
            label: "Sharplight".to_string(),
            base_url: access.base.clone(),
            allow_base_url_edit: false,
            models_endpoint: None,
            supports_structured_output: structured,
            api_format: PostProcessApiFormat::OpenAi,
        };
        let chat = ServerChat {
            provider: &provider,
            model: "gemma-4-26b-a4b",
            bearer: TOKEN.to_string(),
            fault: Mutex::new(None),
            came_back: Mutex::new(None),
            token_refused: &AtomicBool::new(false),
        };
        let _ = block_on(client::over_connections(
            access.connections.clone(),
            flow::run_job(job, &chat),
        ));
        stub.exchange().asked()[0].body.clone()
    }

    /// The bodies of a spoken instruction alone under a prompt with
    /// `${output}`, with the schema and as one message, byte for byte: with
    /// nothing to put in the placeholder's place, the fixed form with the
    /// prompt without it.
    #[test]
    fn an_instruction_alone_under_a_prompt_with_the_placeholder_goes_out_as_these_bodies() {
        let job = Job {
            text: String::new(),
            instruction: Some("Übersetze das bitte auf Englisch.".to_string()),
            prompts: vec![JobPrompt {
                name: "Own".to_string(),
                text: "PROMPT_BEFORE ${output} PROMPT_AFTER".to_string(),
            }],
            request_id: Some("k3m9qa".to_string()),
            time_limit_ms: 30_000,
            ..Job::default()
        };
        for (structured, expected) in [
            (
                true,
                include_str!(
                    "sharplight_post_process/instruction_alone_placeholder_structured_body.json"
                ),
            ),
            (
                false,
                include_str!(
                    "sharplight_post_process/instruction_alone_placeholder_single_body.json"
                ),
            ),
        ] {
            let body = body_of(&job, structured);
            assert_eq!(body, expected.trim_end(), "{structured}: {body}");
        }
    }

    /// DanyWhere (user, 2026-12-12, 284 a): a Sharplight server says nothing
    /// of how long it waited or computed, so the job's answer says nothing
    /// of it either; how long the request took, the app measures itself
    /// (`actions::timing`).
    #[test]
    fn a_sharplight_server_reports_no_times_of_its_own() {
        let stub = HttpStub::start();
        stub.exchange().reply(
            Reply::transcription("Heute ist ein schöner Tag.").after(Duration::from_millis(50)),
        );
        let done = block_on(run_at(&access_to(&stub), &gemma(), &job(), LIMIT)).unwrap();
        assert_eq!((done.waited_ms, done.ms), (0, 0));
    }

    /// DanyWhere (user, 2026-12-12, 284 a): a dictation's post-processing
    /// goes over the connection the link's model list keeps open, instead
    /// of a new TCP + TLS handshake after each pause of more than 30 s.
    #[test]
    fn a_post_processing_goes_over_the_connection_the_links_model_list_keeps_open() {
        let server = KeepAlive::start();
        let link = SharplightClient::start();
        link.set_target(SharplightTarget::from_settings(
            &server.base(),
            "sl_test_key",
        ));
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while link.post_process_offer().is_none() {
            assert!(
                std::time::Instant::now() < end,
                "the link never reached the server"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Whatever the link asks at first (its model list, the map beside
        // it) has been answered and its connection is free again.
        std::thread::sleep(Duration::from_millis(300));

        let server_post_process = SharplightPostProcess(link);
        let done = block_on(server_post_process.run(gemma(), job(), LIMIT)).unwrap();
        assert_eq!(done.text, "Heute ist ein schöner Tag.");

        let seen = server.seen();
        let chat = seen
            .iter()
            .find(|request| request.path.ends_with("/chat/completions"))
            .unwrap_or_else(|| panic!("no post-processing reached the server: {seen:?}"));
        assert!(
            chat.before_on_its_connection > 0,
            "the post-processing opened a connection of its own: {seen:?}"
        );
    }

    /// One request a [`KeepAlive`] server got.
    #[derive(Debug, Clone)]
    struct Seen {
        path: String,
        /// How many requests came on the same connection before it.
        before_on_its_connection: usize,
    }

    /// A server that keeps its connections open, as Caddy in front of a
    /// Sharplight server does: it answers the model list with a chat model
    /// and a chat completion with a text, anything else with 404, and
    /// notes for each request how many came on its connection before it.
    struct KeepAlive {
        address: std::net::SocketAddr,
        /// The path before every path it answers.
        own: String,
        seen: std::sync::Arc<Mutex<Vec<Seen>>>,
    }

    impl KeepAlive {
        /// It keeps its connections open, which `llm_test_server`'s
        /// `http_server` doesn't, but answers as that does only below a path
        /// of its own, which its base ends in, so another test's stray
        /// request is neither answered nor seen.
        fn start() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let own = format!(
                "/test-server-{}-kept-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
            let noted = std::sync::Arc::clone(&seen);
            let path = own.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let noted = std::sync::Arc::clone(&noted);
                    let own = path.clone();
                    std::thread::spawn(move || serve_kept_open(stream, &own, &noted));
                }
            });
            Self { address, own, seen }
        }

        fn base(&self) -> String {
            format!("http://{}{}/v1", self.address, self.own)
        }

        fn seen(&self) -> Vec<Seen> {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    /// Answers the requests on one connection until the other side closes
    /// it, or one comes below another path than `own`.
    fn serve_kept_open(stream: std::net::TcpStream, own: &str, noted: &Mutex<Vec<Seen>>) {
        use std::io::{BufRead, Read, Write};
        let Ok(reading) = stream.try_clone() else {
            return;
        };
        let mut reader = std::io::BufReader::new(reading);
        let mut writer = stream;
        for before_on_its_connection in 0.. {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let Some(path) = line
                .split_whitespace()
                .nth(1)
                .and_then(|target| target.strip_prefix(own))
                .filter(|path| path.starts_with('/'))
                .map(str::to_string)
            else {
                return;
            };
            let mut length = 0;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 {
                    return;
                }
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.trim().eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut body = vec![0u8; length];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            noted
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Seen {
                    path: path.clone(),
                    before_on_its_connection,
                });
            let (status, answer) = if path.ends_with("/models") {
                (
                    "200 OK",
                    r#"{"object":"list","data":[{"id":"gemma-4-12b","object":"model","sharplight":{"kind":"chat"}}]}"#
                        .to_string(),
                )
            } else if path.ends_with("/chat/completions") {
                (
                    "200 OK",
                    Reply::transcription("Heute ist ein schöner Tag.").body,
                )
            } else {
                ("404 Not Found", String::new())
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
            if writer.write_all(reply.as_bytes()).is_err() {
                return;
            }
        }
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

    /// The word list check over the service (user, 2026-12-15): a
    /// job that checks the names asks the server's chat the check's own
    /// question, with the transcript and the candidates alone, and the
    /// check reads the confirmed numbers out of the answer; a refused
    /// token keeps the text as heard.
    #[test]
    fn a_check_of_the_names_asks_the_servers_chat_the_checks_question() {
        use danywhere_core::word_list_check::testing::{pair, FIRST_CONFIRMED, HEARD};
        use danywhere_core::word_list_check::{
            answer_schema, check_on_server, user_content, SYSTEM_PROMPT,
        };
        let found = vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")];
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion(FIRST_CONFIRMED));
        let server = Fixed(access_to(&stub));
        let confirmed = block_on(check_on_server(
            &server,
            gemma(),
            None,
            LIMIT,
            HEARD,
            &found,
        ));
        assert_eq!(confirmed, Ok(vec![pair("Deniware", "DanyWhere")]));
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        let body = asked[0].json();
        assert_eq!(body["model"], "gemma-4-12b");
        assert_eq!(
            body["response_format"]["json_schema"]["schema"],
            answer_schema()
        );
        assert_eq!(body["messages"][0]["content"], SYSTEM_PROMPT);
        assert_eq!(body["messages"][1]["content"], user_content(HEARD, &found));
        assert_eq!(body["messages"].as_array().map(Vec::len), Some(2));

        let stub = HttpStub::start();
        stub.exchange().reply(Reply::status(
            401,
            r#"{"error":{"message":"invalid token","code":"x"}}"#,
        ));
        let refused = block_on(check_on_server(
            &Fixed(access_to(&stub)),
            gemma(),
            None,
            LIMIT,
            HEARD,
            &found,
        ));
        assert_eq!(
            refused.map_err(|failed| failed.reached),
            Err(danywhere_core::failed_request::Reached::Yes)
        );
    }

    /// The server at a fixed access, as the core's post-processing asks it.
    struct Fixed(ChatAccess);

    impl ServerPostProcess for Fixed {
        fn offer(&self) -> Option<ServerOffer> {
            None
        }

        fn offer_within(
            &self,
            _wait: Duration,
        ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>> {
            Box::pin(async { None })
        }

        fn run(
            &self,
            model: JobModel,
            job: Job,
            limit: Duration,
        ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
            Box::pin(async move { run_at(&self.0, &model, &job, limit).await })
        }

        fn warm(&self, _model: JobModel, _job: Job) {}
    }

    #[test]
    fn a_server_that_isnt_reached_got_nothing() {
        let access = ChatAccess::new(
            "http://127.0.0.1:9/v1".to_string(),
            Some(TOKEN.to_string()),
            reqwest::Client::new(),
        );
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

    /// DanyWhere: no text may be lost: an answer whose list doesn't fit the
    /// request fails the job, and what came back goes to the app for
    /// History (`FailedRequest::answer`), never into a `Debug` output.
    #[test]
    fn an_answer_that_would_lose_text_comes_back_for_history() {
        const CAME: &str = r#"{"parts":["Heute ist", "ein schöner Tag."]}"#;
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion(CAME));
        let answer = block_on(run_at(&access_to(&stub), &gemma(), &job(), LIMIT));
        assert_eq!(
            answer,
            Err(ServerJobError::Unusable {
                reason: FailureReason::ImplausibleReply,
                answer: UnusableAnswer::new(CAME),
            })
        );
        assert!(!format!("{answer:?}").contains("schöner"), "{answer:?}");
        assert_eq!(stub.exchange().asked().len(), 1);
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

    // --- A sign-in's token the server refused --------------------------

    mod refused_token {
        use super::*;
        use danywhere_transcription::sharplight_client::stub::{Answer, Request, Stub};
        use danywhere_transcription::sharplight_client::{BearerFuture, BearerSource};
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;
        use std::time::Instant;

        const MODELS: &str = r#"{"object":"list","data":[{"id":"gemma-4-12b","object":"model","sharplight":{"kind":"chat"}}]}"#;
        const REFUSED: &str = r#"{"error":{"message":"invalid token","code":"invalid_api_key"}}"#;
        const CHAT: &str = "/v1/chat/completions";

        /// What a renewal does besides renewing, where it does more.
        type OnRenewal = Box<dyn Fn() + Send + Sync>;

        /// A sign-in that holds `<prefix>1` until a refusal renews it.
        struct Renewing {
            prefix: &'static str,
            identity: &'static str,
            held: Mutex<Option<String>>,
            renewals: AtomicUsize,
            renewal_fails: Mutex<Option<BearerFault>>,
            /// How long a renewal takes.
            renewal_takes: Mutex<Duration>,
            /// How long the first token takes.
            bearer_takes: Mutex<Duration>,
            on_renewal: Mutex<Option<OnRenewal>>,
        }

        impl Renewing {
            fn new() -> Arc<Self> {
                Self::named("slt_", "github:sub-renewing")
            }

            fn named(prefix: &'static str, identity: &'static str) -> Arc<Self> {
                Arc::new(Self {
                    prefix,
                    identity,
                    held: Mutex::new(Some(format!("{prefix}1"))),
                    renewals: AtomicUsize::new(0),
                    renewal_fails: Mutex::new(None),
                    renewal_takes: Mutex::new(Duration::ZERO),
                    bearer_takes: Mutex::new(Duration::ZERO),
                    on_renewal: Mutex::new(None),
                })
            }
        }

        impl BearerSource for Renewing {
            fn identity(&self) -> String {
                self.identity.to_string()
            }

            fn bearer(&self) -> BearerFuture<'_> {
                let held = self.held.lock().unwrap().clone();
                let takes = *self.bearer_takes.lock().unwrap();
                Box::pin(async move {
                    tokio::time::sleep(takes).await;
                    held.ok_or(BearerFault::Expired)
                })
            }

            fn renew_refused(&self, token: &str) -> BearerFuture<'_> {
                let n = self.renewals.fetch_add(1, Ordering::SeqCst) + 2;
                if let Some(also) = self.on_renewal.lock().unwrap().as_ref() {
                    also();
                }
                let answer = match *self.renewal_fails.lock().unwrap() {
                    Some(fault) => Err(fault),
                    None => {
                        let mut held = self.held.lock().unwrap();
                        if held.as_deref() == Some(token) {
                            *held = Some(format!("{}{n}", self.prefix));
                        }
                        held.clone().ok_or(BearerFault::Expired)
                    }
                };
                let takes = *self.renewal_takes.lock().unwrap();
                Box::pin(async move {
                    tokio::time::sleep(takes).await;
                    answer
                })
            }
        }

        /// A server whose chat refuses the tokens `refused` with 401 and
        /// answers every other one.
        fn chat_refusing(refused: &[&str]) -> Stub {
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            let refused: Vec<String> = refused
                .iter()
                .map(|token| format!("Bearer {token}"))
                .collect();
            let done = Reply::transcription("Heute ist ein schöner Tag.").body;
            stub.handle(
                CHAT,
                Arc::new(move |request: &Request| {
                    let bearer = request.headers.get("authorization").cloned();
                    if bearer.is_some_and(|bearer| refused.contains(&bearer)) {
                        Answer::json(401, REFUSED)
                    } else {
                        Answer::json(200, &done)
                    }
                }),
            );
            stub
        }

        /// [`chat_refusing`], and a link to it asking with `target`.
        fn server(
            refused: &[&str],
            target: impl Fn(&str) -> Option<SharplightTarget>,
        ) -> (Stub, SharplightClient) {
            let stub = chat_refusing(refused);
            let link = SharplightClient::start();
            link.set_target(target(&stub.base()));
            (stub, link)
        }

        fn signed_in(source: &Arc<Renewing>) -> impl Fn(&str) -> Option<SharplightTarget> + '_ {
            move |base| {
                SharplightTarget::signed_in(base, Arc::clone(source) as Arc<dyn BearerSource>)
            }
        }

        fn tokens(stub: &Stub) -> Vec<String> {
            stub.seen_at(CHAT)
                .iter()
                .filter_map(|request| request.headers.get("authorization").cloned())
                .map(|bearer| bearer.trim_start_matches("Bearer ").to_string())
                .collect()
        }

        #[test]
        fn a_refused_token_is_renewed_once_and_the_job_asked_again() {
            let source = Renewing::new();
            let (stub, link) = server(&["slt_1"], signed_in(&source));
            let done = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            assert_eq!(
                done.map(|done| done.text),
                Ok("Heute ist ein schöner Tag.".to_string())
            );
            assert_eq!(tokens(&stub), ["slt_1", "slt_2"]);
            assert_eq!(source.renewals.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn a_renewed_token_refused_again_stands_as_a_401_did_and_keeps_the_sign_in() {
            let source = Renewing::new();
            let (stub, link) = server(&["slt_1", "slt_2"], signed_in(&source));
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            // The server got the text and refused it: the dictation goes in
            // as dictated, and History says that the server had it.
            assert_eq!(answer, Err(ServerJobError::Refused(ErrorCode::Unknown)));
            assert_eq!(tokens(&stub), ["slt_1", "slt_2"]);
            assert_eq!(source.renewals.load(Ordering::SeqCst), 1);
            assert_eq!(*source.held.lock().unwrap(), Some("slt_2".to_string()));
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(stub.seen_at(CHAT).len(), 2);
        }

        #[test]
        fn a_renewal_that_fails_leaves_the_refusal_and_asks_nothing_more() {
            for fault in [BearerFault::Unreachable, BearerFault::Busy] {
                let source = Renewing::new();
                *source.renewal_fails.lock().unwrap() = Some(fault);
                let (stub, link) = server(&["slt_1"], signed_in(&source));
                let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
                assert_eq!(
                    answer,
                    Err(ServerJobError::Refused(ErrorCode::Unknown)),
                    "{fault:?}"
                );
                assert_eq!(tokens(&stub), ["slt_1"], "{fault:?}");
                assert!(source.held.lock().unwrap().is_some(), "{fault:?}");
            }
        }

        #[test]
        fn a_key_the_person_typed_is_never_asked_again() {
            let (stub, link) = server(&["sl_typed_key"], |base| {
                SharplightTarget::from_settings(base, "sl_typed_key")
            });
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            assert_eq!(answer, Err(ServerJobError::Refused(ErrorCode::Unknown)));
            assert_eq!(tokens(&stub), ["sl_typed_key"]);
        }

        /// A 401 that is a page of something in between (a hotel's sign-in
        /// page) is no refusal of the server's: nothing is renewed.
        #[test]
        fn a_401_page_of_something_in_between_renews_nothing() {
            let source = Renewing::new();
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            stub.handle(CHAT, Arc::new(|_: &Request| Answer::html(401)));
            let link = SharplightClient::start();
            link.set_target(signed_in(&source)(&stub.base()));
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            assert!(answer.is_err(), "{answer:?}");
            assert_eq!(tokens(&stub), ["slt_1"]);
            assert_eq!(source.renewals.load(Ordering::SeqCst), 0);
        }

        /// A renewal that hangs keeps the dictation no longer than its
        /// post-processing's time limit.
        #[test]
        fn a_renewal_that_hangs_ends_within_the_jobs_time_limit() {
            let source = Renewing::new();
            *source.renewal_takes.lock().unwrap() = Duration::from_secs(5);
            let (stub, link) = server(&["slt_1"], signed_in(&source));
            let limit = Duration::from_millis(800);
            let started = Instant::now();
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), limit));
            let took = started.elapsed();
            assert!(answer.is_err(), "{answer:?}");
            assert!(took < limit + Duration::from_millis(500), "{took:?}");
            assert_eq!(tokens(&stub), ["slt_1"]);
        }

        /// A first token that takes longer than the job's time limit costs
        /// the job nothing, as before a refused token was renewed: the limit
        /// begins once the token is there.
        #[test]
        fn a_slow_first_token_costs_the_job_nothing() {
            let source = Renewing::new();
            *source.bearer_takes.lock().unwrap() = Duration::from_millis(1200);
            let (stub, link) = server(&[], signed_in(&source));
            let done = block_on(SharplightPostProcess(link).run(
                gemma(),
                job(),
                Duration::from_millis(800),
            ));
            assert_eq!(
                done.map(|done| done.text),
                Ok("Heute ist ein schöner Tag.".to_string())
            );
            assert_eq!(tokens(&stub), ["slt_1"]);
        }

        /// The settings move to another server while the job's token is
        /// renewed: the renewed token never goes to the server the job was
        /// sent to, nor anywhere else.
        #[test]
        fn a_token_renewed_while_the_server_changes_goes_nowhere() {
            let first = Renewing::new();
            let other = Renewing::named("b_", "github:sub-other");
            let (stub, link) = server(&["slt_1"], signed_in(&first));
            let elsewhere = chat_refusing(&[]);
            {
                let link = link.clone();
                let base = elsewhere.base();
                let other = Arc::clone(&other);
                *first.on_renewal.lock().unwrap() = Some(Box::new(move || {
                    link.set_target(SharplightTarget::signed_in(
                        &base,
                        Arc::clone(&other) as Arc<dyn BearerSource>,
                    ));
                }));
            }
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            assert_eq!(answer, Err(ServerJobError::Refused(ErrorCode::Unknown)));
            assert_eq!(tokens(&stub), ["slt_1"]);
            assert!(tokens(&elsewhere).is_empty());
        }

        /// The settings moved to another server before the refusal came
        /// back: the other server's sign-in renews nothing for this job,
        /// and none of its tokens goes to the server the job was sent to.
        #[test]
        fn a_refusal_after_the_server_changed_renews_nothing() {
            let first = Renewing::new();
            let other = Renewing::named("b_", "github:sub-other");
            let elsewhere = chat_refusing(&[]);
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            let link = SharplightClient::start();
            link.set_target(signed_in(&first)(&stub.base()));
            {
                let link = link.clone();
                let base = elsewhere.base();
                let other = Arc::clone(&other);
                stub.handle(
                    CHAT,
                    Arc::new(move |_: &Request| {
                        link.set_target(SharplightTarget::signed_in(
                            &base,
                            Arc::clone(&other) as Arc<dyn BearerSource>,
                        ));
                        Answer::json(401, REFUSED)
                    }),
                );
            }
            let answer = block_on(SharplightPostProcess(link).run(gemma(), job(), LIMIT));
            assert_eq!(answer, Err(ServerJobError::Refused(ErrorCode::Unknown)));
            assert_eq!(tokens(&stub), ["slt_1"]);
            assert!(tokens(&elsewhere).is_empty());
            assert_eq!(first.renewals.load(Ordering::SeqCst), 0);
            assert_eq!(other.renewals.load(Ordering::SeqCst), 0);
        }
    }
}

//! DanyWhere: the providers' HTTP client as the app asks it. The requests
//! themselves (OpenAI's chat completions, Anthropic's Messages, the model
//! list, the warm-up) are `danywhere_llm::client`'s, which takes a provider
//! whose address, key and model are resolved and which the program
//! `danywhere-server` uses too. This module keeps the names the app's
//! callers know and does first what only the app can:
//!
//! - **the local model**: its helper is started when needed, and the
//!   helper's address and key replace the stored ones (`local_llm::resolve`);
//!   its models are listed from the catalog, without a server;
//! - **ChatGPT's plan** (the format `Responses`): its requests go out with
//!   the session of the sign-in (`post_process_signin`, `llm_responses`),
//!   which the client's crate doesn't hold. That crate answers such a
//!   provider with an error, and never gets one from here.

use crate::post_process_signin::session::PlanSession;
use danywhere_core::post_process_effort::{
    effort_rejection_key, is_known_rejected, remember_rejection, EffortMemory,
};
use danywhere_core::post_process_failure::STATUS_ERROR_PREFIX;
use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
use danywhere_llm::client::{
    build_headers, report_reqwest_error, sanitized_url_for_log, shared_client,
};
use log::{debug, info};
use reqwest::header::{HeaderMap, CONTENT_TYPE};
use serde_json::Value;
use std::time::Duration;

pub use danywhere_llm::client::{Completion, ReasoningRequest, DANYWHERE_USER_AGENT};

/// Send a chat completion request to an OpenAI-compatible API
/// Returns Ok(Some(content)) on success, Ok(None) if response has no content,
/// or Err on actual errors (HTTP, parsing, etc.)
/// DanyWhere: the content comes in a [`Completion`], which also says whether
/// the chosen effort was refused.
/// DanyWhere: `plan` is the app's ChatGPT session, asked only for ChatGPT's
/// plan (the format `Responses`); `None`: there is none, and such a request
/// asks to sign in (`session::NO_SESSION`).
pub async fn send_chat_completion(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    api_key: String,
    model: &str,
    prompt: String,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    // DanyWhere: ChatGPT's plan, the one message as its input.
    if provider.api_format == PostProcessApiFormat::Responses {
        return send_responses(plan, provider, model, None, &prompt, None, reasoning).await;
    }
    // Anthropic's format goes out to the provider as it stands, as it always
    // did: the local model speaks OpenAI's.
    if provider.api_format == PostProcessApiFormat::Anthropic {
        return danywhere_llm::client::send_chat_completion(
            provider, api_key, model, prompt, reasoning,
        )
        .await;
    }

    send_chat_completion_with_schema(
        plan, provider, api_key, model, prompt, None, None, reasoning,
    )
    .await
}

/// Send a chat completion request with structured output support.
/// When json_schema is provided, uses structured outputs mode.
/// system_prompt is used as the system message when provided.
///
/// DanyWhere: what `reasoning` asks for, which fields carry it and what
/// happens when an endpoint refuses them is the client's
/// (`danywhere_llm::client::send_chat_completion_with_schema`).
/// DanyWhere: `plan` is the app's ChatGPT session, asked only for ChatGPT's
/// plan (the format `Responses`); `None`: there is none, and such a request
/// asks to sign in (`session::NO_SESSION`).
#[allow(clippy::too_many_arguments)]
pub async fn send_chat_completion_with_schema(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    api_key: String,
    model: &str,
    user_content: String,
    system_prompt: Option<String>,
    json_schema: Option<Value>,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    // DanyWhere: ChatGPT's plan, the system prompt as its instructions.
    if provider.api_format == PostProcessApiFormat::Responses {
        return send_responses(
            plan,
            provider,
            model,
            system_prompt.as_deref(),
            &user_content,
            json_schema.as_ref(),
            reasoning,
        )
        .await;
    }
    // DanyWhere: the local model's own server, started when needed; its
    // address and key replace the stored ones (`local_llm::resolve`). It
    // isn't unloaded while the request runs, however long it takes.
    let _runs = crate::local_llm::request_runs(provider, model);
    let (resolved, api_key) =
        crate::local_llm::resolve(provider, &api_key, model, crate::local_llm::Asker::Request)
            .await?;
    danywhere_llm::client::send_chat_completion_with_schema(
        &resolved,
        api_key,
        model,
        user_content,
        system_prompt,
        json_schema,
        reasoning,
    )
    .await
}

/// DanyWhere: one post-processing request through ChatGPT's plan (the
/// provider format `Responses`, `llm_responses`), with the session's access
/// token, refreshed first when due (`post_process_signin::session`). The
/// plan route takes no `system` message, so a system prompt goes as
/// `instructions`. An effort the model refuses (400 on `reasoning.effort`)
/// is dropped, as for the other formats, and not sent again while the app
/// runs; the answer says it came without it.
async fn send_responses(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    model: &str,
    instructions: Option<&str>,
    input: &str,
    json_schema: Option<&Value>,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    let Some(plan) = plan else {
        return Err(crate::post_process_signin::session::NO_SESSION.to_string());
    };
    send_responses_with(
        plan.store(),
        plan.token_url(),
        provider,
        model,
        instructions,
        input,
        json_schema,
        reasoning,
    )
    .await
}

/// DanyWhere: [`send_responses`] with the session of `store`, refreshed
/// through `token_url`. Review of 2026-11-27, M2: an access token the plan
/// refuses before its expiry (signed out in ChatGPT's settings, say) is
/// renewed once and the request asked again; refused again, the sign-in
/// ends and the error reads as `sign-in-expired`.
#[allow(clippy::too_many_arguments)]
async fn send_responses_with(
    store: &dyn crate::post_process_signin::session::SessionStore,
    token_url: &str,
    provider: &PostProcessProvider,
    model: &str,
    instructions: Option<&str>,
    input: &str,
    json_schema: Option<&Value>,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    use crate::post_process_signin::session;
    let token_client = crate::post_process_signin::token_client::token_client()?;
    let signed_in =
        session::fresh_session(store, &token_client, token_url, session::unix_now()).await?;
    let client = shared_client(&provider.base_url)?;
    // `X-Title`, `Referer`, `User-Agent`; the bearer and the content type
    // are `llm_responses`'.
    let mut headers = build_headers(provider, "")?;
    headers.remove(CONTENT_TYPE);
    let effort = reasoning.effort.as_deref();
    let rejection = effort.map(|level| effort_rejection_key(provider, model, level));
    let memory = &reasoning.effort_memory;
    let skipped = rejection
        .as_deref()
        .is_some_and(|key| is_known_rejected(memory, key));
    let mut attempt = PlanAttempt {
        request: crate::llm_responses::ResponsesRequest {
            model,
            instructions,
            input,
            effort: if skipped { None } else { effort },
            json_schema,
            timeout: None,
        },
        effort_ignored: skipped,
        rejection,
        effort_memory: memory,
    };
    debug!(
        "Sending a request through ChatGPT's plan to {}",
        sanitized_url_for_log(&provider.base_url)
    );
    let error = match send_plan(
        client,
        provider,
        &signed_in.access_token,
        &headers,
        &mut attempt,
    )
    .await
    {
        Err(error) if refuses_sign_in(&error) => error,
        answered => return answered,
    };
    info!(
        "ChatGPT's plan refused the sign-in (status {:?})",
        danywhere_core::post_process_failure::error_status(&error)
    );
    let renewed =
        session::renewed_after_refusal(store, &token_client, token_url, &signed_in).await?;
    match send_plan(
        client,
        provider,
        &renewed.access_token,
        &headers,
        &mut attempt,
    )
    .await
    {
        Err(error) if refuses_sign_in(&error) => {
            session::end_refused(store, &renewed).await;
            Err(format!(
                "{} ChatGPT's plan refused the renewed sign-in (status {})",
                danywhere_core::post_process_failure::SIGN_IN_EXPIRED_PREFIX,
                danywhere_core::post_process_failure::error_status(&error).unwrap_or_default()
            ))
        }
        answered => answered,
    }
}

/// DanyWhere: one request through ChatGPT's plan and what its effort did.
struct PlanAttempt<'a> {
    request: crate::llm_responses::ResponsesRequest<'a>,
    /// The answer came without the profile's effort.
    effort_ignored: bool,
    /// Where a refused effort is remembered (`remember_rejection`).
    rejection: Option<String>,
    /// What it is remembered in: the request's.
    effort_memory: &'a EffortMemory,
}

/// DanyWhere: `attempt` with the access token `bearer`. An effort the model
/// refuses (400 on `reasoning.effort`) is dropped and asked once more
/// without it, and not sent again while the app runs.
async fn send_plan(
    client: &reqwest::Client,
    provider: &PostProcessProvider,
    bearer: &str,
    headers: &HeaderMap,
    attempt: &mut PlanAttempt<'_>,
) -> Result<Completion, String> {
    let completion = |text: String, effort_ignored: bool| Completion {
        content: (!text.is_empty()).then_some(text),
        effort_ignored,
    };
    let base_url = &provider.base_url;
    match crate::llm_responses::send(client, base_url, bearer, headers, &attempt.request).await {
        Ok(text) => Ok(completion(text, attempt.effort_ignored)),
        Err(error) if attempt.request.effort.is_some() && refuses_effort(&error) => {
            info!(
                "ChatGPT's plan refused the effort for '{}'; retrying without it",
                attempt.request.model
            );
            attempt.request.effort = None;
            attempt.effort_ignored = true;
            let text =
                crate::llm_responses::send(client, base_url, bearer, headers, &attempt.request)
                    .await?;
            if let Some(key) = attempt.rejection.take() {
                remember_rejection(attempt.effort_memory, key);
            }
            Ok(completion(text, true))
        }
        Err(error) => Err(error),
    }
}

/// DanyWhere: whether the plan refused the sign-in itself: a 401 or 403
/// that names no other reason (not the plan's limit, a plan apps may not
/// use, a missing model or credit).
fn refuses_sign_in(error: &str) -> bool {
    use danywhere_core::post_process_failure::{classify_llm_error, error_status, FailureReason};
    matches!(error_status(error), Some(401 | 403))
        && matches!(
            classify_llm_error(error, true),
            FailureReason::KeyRefused | FailureReason::SignInExpired
        )
}

/// DanyWhere: whether `error` is a 400 refusing `reasoning.effort`.
fn refuses_effort(error: &str) -> bool {
    error
        .strip_prefix(STATUS_ERROR_PREFIX)
        .is_some_and(|rest| rest.starts_with("400") && rest.contains("reasoning.effort"))
}

/// Fetch available models from an OpenAI-compatible API
/// Returns a list of model IDs
/// DanyWhere: `time_limit` comes from the settings (Handy: a fixed 15 s);
/// what a provider's list says about effort goes into `effort_memory`.
/// DanyWhere: `plan` is the app's ChatGPT session, asked only for ChatGPT's
/// plan (the format `Responses`); `None`: there is none, and such a request
/// asks to sign in (`session::NO_SESSION`).
pub async fn fetch_models(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    api_key: String,
    time_limit: Duration,
    effort_memory: &EffortMemory,
) -> Result<Vec<String>, String> {
    // DanyWhere: ChatGPT's plan lists the account's models with the
    // session's token (`chatgpt::list_models`).
    if provider.api_format == PostProcessApiFormat::Responses {
        let session = crate::post_process_signin::session::current(plan).await?;
        let client = crate::http_route::builder_for(&provider.base_url)
            .timeout(time_limit)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| report_reqwest_error("Failed to build HTTP client", &e))?;
        return crate::post_process_signin::chatgpt::list_models(
            &client,
            &provider.base_url,
            &session,
        )
        .await;
    }
    // DanyWhere: the local models are DanyWhere's own; listing them needs
    // no server.
    if provider.id == crate::local_llm::PROVIDER_ID {
        return Ok(crate::local_llm::catalog::models()
            .iter()
            .map(|model| model.id.to_string())
            .collect());
    }
    danywhere_llm::client::fetch_models(provider, api_key, time_limit, effort_memory).await
}

/// DanyWhere: asks `provider` for a one-token answer from `model`, so that a
/// server on this computer loads the model (`model_warmup`). The answer
/// itself is thrown away; only whether the server took the request counts.
/// DanyWhere: `plan` is the app's ChatGPT session, asked only for ChatGPT's
/// plan (the format `Responses`); `None`: there is none, and such a request
/// asks to sign in (`session::NO_SESSION`).
pub async fn send_warmup(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    api_key: &str,
    model: &str,
    system: Option<&str>,
    time_limit: Duration,
) -> Result<(), String> {
    send_warmup_with_schema(plan, provider, api_key, model, system, None, time_limit).await
}

/// DanyWhere: [`send_warmup`] that asks for the answer in `json_schema`, as
/// the structured request after the recording will
/// (`danywhere_llm::client::send_warmup_with_schema`).
pub async fn send_warmup_with_schema(
    plan: Option<&PlanSession>,
    provider: &PostProcessProvider,
    api_key: &str,
    model: &str,
    system: Option<&str>,
    json_schema: Option<&Value>,
    time_limit: Duration,
) -> Result<(), String> {
    // DanyWhere: through ChatGPT's plan a request would cost plan usage
    // and load nothing; only the session is made fresh.
    if provider.api_format == PostProcessApiFormat::Responses {
        return crate::post_process_signin::session::current(plan)
            .await
            .map(|_| ());
    }
    // DanyWhere: for the local model this starts its server; nobody waits
    // for a warm-up's answer (`local_llm::Asker`).
    let _runs = crate::local_llm::warm_up_runs(provider);
    let (resolved, api_key) =
        crate::local_llm::resolve(provider, api_key, model, crate::local_llm::Asker::WarmUp)
            .await?;
    danywhere_llm::client::send_warmup_with_schema(
        &resolved,
        &api_key,
        model,
        system,
        json_schema,
        time_limit,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::llm_test_server::{http_server_calling, Reply};
    use danywhere_llm::client::testing::provider;
    use std::sync::Mutex;

    // ---- DanyWhere: ChatGPT's plan over the Responses API (strand Z) -------

    const PLAN_ACCESS: &str = "test-plan-access-token";

    /// The plan session the tests here ask with: one that is not due, so no
    /// refresh is asked for.
    #[derive(Default)]
    struct TestPlanStore(crate::post_process_signin::session::RefreshLock);

    impl crate::post_process_signin::session::SessionStore for TestPlanStore {
        fn refresh_lock(&self) -> &crate::post_process_signin::session::RefreshLock {
            &self.0
        }
        fn load(&self) -> Option<crate::post_process_signin::chatgpt::ChatGptSession> {
            Some(crate::post_process_signin::chatgpt::ChatGptSession {
                client_id: "app_client_test".to_string(),
                access_token: PLAN_ACCESS.to_string(),
                refresh_token: "test-plan-refresh".to_string(),
                expires_at: i64::MAX / 2,
                email: None,
                plan: None,
                subject: "user-test".to_string(),
                earliest_refresh_at: None,
            })
        }
        fn save(
            &self,
            _session: &crate::post_process_signin::chatgpt::ChatGptSession,
        ) -> Result<(), String> {
            Ok(())
        }
        fn expire(&self) {}
    }

    /// The plan session a test asks with, its own.
    fn plan_session() -> PlanSession {
        PlanSession::new(
            std::sync::Arc::new(TestPlanStore::default()),
            "http://127.0.0.1:9/never".to_string(),
        )
    }

    fn plan_provider(base_url: &str) -> PostProcessProvider {
        PostProcessProvider {
            api_format: PostProcessApiFormat::Responses,
            supports_structured_output: true,
            ..provider("chatgpt", base_url)
        }
    }

    /// One request as the plan's fake server saw it.
    #[derive(Debug, Clone)]
    struct PlanRequest {
        line: String,
        authorization: Option<String>,
        body: Value,
    }

    /// Answers one request per entry (status, content type, body), in turn,
    /// and keeps the requests (`llm_test_server::http_server`: only a
    /// request below its own path, each connection on a thread of its own;
    /// a request's line names its target below that path).
    async fn serve_plan(
        replies: Vec<(&'static str, &'static str, &'static str)>,
    ) -> (String, std::sync::Arc<Mutex<Vec<PlanRequest>>>) {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let replies = replies
            .into_iter()
            .map(|(status, content_type, body)| Reply::whole(status, content_type, body))
            .collect();
        let url = http_server_calling(replies, move |request| {
            let line = request.line();
            kept.lock().unwrap().push(PlanRequest {
                line: line
                    .rsplit_once(' ')
                    .map_or(line.as_str(), |(l, _)| l)
                    .to_string(),
                authorization: request.header("authorization"),
                body: serde_json::from_str(&request.body).unwrap_or(Value::Null),
            });
        });
        (url, seen)
    }

    const SSE: &str = "text/event-stream";
    const PLAN_OK: &str = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Clean\"}\n\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"ed\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"output\":[]}}\n\n";
    const PLAN_EMPTY: &str =
        "data: {\"type\":\"response.completed\",\"response\":{\"output\":[]}}\n\n";
    const PLAN_REFUSES_EFFORT: &str = r#"{"error": {"code": "unsupported_value", "message": "Unsupported value: 'xhigh' is not supported with the 'gpt-test' model.", "param": "reasoning.effort", "type": "invalid_request_error"}}"#;
    const PLAN_LIMIT: &str = r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"You have reached your plan's usage limit."}}"#;

    fn plan_requests(seen: &std::sync::Arc<Mutex<Vec<PlanRequest>>>) -> Vec<PlanRequest> {
        seen.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn the_plan_gets_the_structured_request_on_responses_with_the_sessions_token() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![("200 OK", SSE, PLAN_OK)]).await;
        let schema = serde_json::json!({"type": "object"});
        let reply = send_chat_completion_with_schema(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            "gpt-6.2-sol",
            "the transcript".to_string(),
            Some("the frame".to_string()),
            Some(schema.clone()),
            &ReasoningRequest {
                effort: Some("low".to_string()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: false,
            })
        );
        let requests = plan_requests(&seen);
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.line, "POST /responses");
        assert_eq!(
            request.authorization.as_deref(),
            Some(format!("Bearer {PLAN_ACCESS}").as_str())
        );
        let body = &request.body;
        assert_eq!(body["model"], "gpt-6.2-sol");
        assert_eq!(body["instructions"], "the frame");
        assert_eq!(body["input"][0]["role"], "user");
        assert_eq!(body["input"][0]["content"], "the transcript");
        assert_eq!(body["reasoning"]["effort"], "low");
        assert_eq!(body["text"]["format"]["type"], "json_schema");
        assert_eq!(body["text"]["format"]["schema"], schema);
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert!(body.get("messages").is_none(), "{body}");
    }

    /// The plan takes no answer limit, so none is named for an hour of
    /// dictation either, and its answer comes whole.
    #[tokio::test]
    async fn an_hour_of_dictation_comes_back_whole_from_the_plan() {
        let plan = plan_session();
        let text = "Wir treffen uns am Nachmittag. ".repeat(1780);
        let delta = serde_json::json!({"type": "response.output_text.delta", "delta": text});
        let stream = format!(
            "data: {delta}\n\ndata: {{\"type\":\"response.completed\",\"response\":{{\"output\":[]}}}}\n\n"
        );
        let (base_url, seen) =
            serve_plan(vec![("200 OK", SSE, Box::leak(stream.into_boxed_str()))]).await;
        let reply = send_chat_completion(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            "gpt-6.2-sol",
            text.clone(),
            &ReasoningRequest {
                answer_bytes: text.len(),
                ..Default::default()
            },
        )
        .await;
        assert!(reply.is_ok_and(|reply| reply.content.is_some_and(|content| content == text)));
        let body = &plan_requests(&seen)[0].body;
        for field in ["max_tokens", "max_completion_tokens", "max_output_tokens"] {
            assert!(body.get(field).is_none(), "{field}");
        }
    }

    #[tokio::test]
    async fn the_plan_gets_the_single_message_as_its_input() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![("200 OK", SSE, PLAN_OK)]).await;
        let reply = send_chat_completion(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            "gpt-6.2-sol",
            "frame, prompt and transcript".to_string(),
            &ReasoningRequest::default(),
        )
        .await;
        assert_eq!(
            reply.map(|completion| completion.content),
            Ok(Some("Cleaned".to_string()))
        );
        let body = plan_requests(&seen)[0].body.clone();
        assert_eq!(body["input"][0]["content"], "frame, prompt and transcript");
        assert!(body.get("instructions").is_none(), "{body}");
        assert!(body.get("reasoning").is_none(), "{body}");
    }

    #[tokio::test]
    async fn an_empty_answer_of_the_plan_has_no_content() {
        let plan = plan_session();
        let (base_url, _seen) = serve_plan(vec![("200 OK", SSE, PLAN_EMPTY)]).await;
        let reply = send_chat_completion(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            "gpt-6.2-sol",
            "prompt".to_string(),
            &ReasoningRequest::default(),
        )
        .await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: None,
                effort_ignored: false,
            })
        );
    }

    #[tokio::test]
    async fn an_effort_the_plan_refuses_is_dropped_reported_and_not_sent_again() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![
            ("400 Bad Request", "application/json", PLAN_REFUSES_EFFORT),
            ("200 OK", SSE, PLAN_OK),
            ("200 OK", SSE, PLAN_OK),
        ])
        .await;
        let provider = plan_provider(&base_url);
        let reasoning = ReasoningRequest {
            effort: Some("xhigh".to_string()),
            ..Default::default()
        };
        let ask = || {
            send_chat_completion(
                Some(&plan),
                &provider,
                String::new(),
                "gpt-test-refused-effort",
                "prompt".to_string(),
                &reasoning,
            )
        };
        assert_eq!(
            ask().await,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: true,
            })
        );
        assert_eq!(
            ask().await,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: true,
            })
        );
        let requests = plan_requests(&seen);
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].body["reasoning"]["effort"], "xhigh");
        assert!(requests[1].body.get("reasoning").is_none());
        assert!(requests[2].body.get("reasoning").is_none(), "not again");
    }

    #[tokio::test]
    async fn a_plan_limit_keeps_the_status_form_and_its_reason() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![(
            "429 Too Many Requests",
            "application/json",
            PLAN_LIMIT,
        )])
        .await;
        let error = send_chat_completion(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            "gpt-6.2-sol",
            "prompt".to_string(),
            &ReasoningRequest::default(),
        )
        .await
        .expect_err("the limit");
        assert!(error.starts_with(STATUS_ERROR_PREFIX), "{error}");
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, true),
            danywhere_core::post_process_failure::FailureReason::PlanLimit
        );
        assert_eq!(plan_requests(&seen).len(), 1);
    }

    #[tokio::test]
    async fn the_plans_model_list_comes_from_the_account() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![(
            "200 OK",
            "application/json",
            r#"{"models":[{"slug":"gpt-6.2-sol","visibility":"list"},{"slug":"gpt-internal","visibility":"hide"},{"slug":"gpt-6.1-terra","visibility":"list"}]}"#,
        )])
        .await;
        let models = fetch_models(
            Some(&plan),
            &plan_provider(&base_url),
            String::new(),
            Duration::from_secs(5),
            &EffortMemory::new(),
        )
        .await;
        assert_eq!(
            models,
            Ok(vec!["gpt-6.2-sol".to_string(), "gpt-6.1-terra".to_string()])
        );
        let request = &plan_requests(&seen)[0];
        assert_eq!(request.line, "GET /models");
        assert_eq!(
            request.authorization.as_deref(),
            Some(format!("Bearer {PLAN_ACCESS}").as_str())
        );
    }

    #[tokio::test]
    async fn warming_the_plan_up_sends_no_request() {
        let plan = plan_session();
        let (base_url, seen) = serve_plan(vec![("200 OK", SSE, PLAN_OK)]).await;
        let reply = send_warmup(
            Some(&plan),
            &plan_provider(&base_url),
            "",
            "gpt-6.2-sol",
            None,
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(reply, Ok(()));
        assert!(plan_requests(&seen).is_empty());
    }

    // ---- review of 2026-11-27, M2: a sign-in the plan refuses ------------

    /// A plan session of each test's own, and what happened to it.
    struct RefusedPlanStore {
        refresh: crate::post_process_signin::session::RefreshLock,
        session: Mutex<Option<crate::post_process_signin::chatgpt::ChatGptSession>>,
        saved: std::sync::atomic::AtomicUsize,
        expired: std::sync::atomic::AtomicBool,
    }

    impl RefusedPlanStore {
        /// A session whose access token is not due for a refresh.
        fn new() -> Self {
            RefusedPlanStore {
                refresh: Default::default(),
                session: Mutex::new(Some(crate::post_process_signin::chatgpt::ChatGptSession {
                    client_id: "app_client_test".to_string(),
                    access_token: "access-old".to_string(),
                    refresh_token: "refresh-old".to_string(),
                    expires_at: i64::MAX / 2,
                    email: None,
                    plan: None,
                    subject: "user-test".to_string(),
                    earliest_refresh_at: None,
                })),
                saved: Default::default(),
                expired: Default::default(),
            }
        }

        fn was_expired(&self) -> bool {
            self.expired.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl crate::post_process_signin::session::SessionStore for RefusedPlanStore {
        fn refresh_lock(&self) -> &crate::post_process_signin::session::RefreshLock {
            &self.refresh
        }
        fn load(&self) -> Option<crate::post_process_signin::chatgpt::ChatGptSession> {
            self.session.lock().unwrap().clone()
        }
        fn save(
            &self,
            session: &crate::post_process_signin::chatgpt::ChatGptSession,
        ) -> Result<(), String> {
            self.saved.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *self.session.lock().unwrap() = Some(session.clone());
            Ok(())
        }
        fn expire(&self) {
            self.expired
                .store(true, std::sync::atomic::Ordering::SeqCst);
            *self.session.lock().unwrap() = None;
        }
    }

    const PLAN_REFUSED_401: &str =
        r#"{"error":{"code":"invalid_token","message":"The access token is invalid."}}"#;
    const PLAN_NOT_ELIGIBLE_403: &str = r#"{"error":{"code":"subscription_sharing_user_not_eligible","message":"This plan can't be used by apps."}}"#;
    const RENEWED_TOKENS: &str = r#"{"access_token":"access-new","refresh_token":"refresh-new","token_type":"Bearer","expires_in":3600,"scope":"openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"}"#;
    const DEAD_REFRESH: &str = r#"{"error":"invalid_grant"}"#;

    /// One request through the plan with `store`, its tokens renewed at the
    /// same fake server.
    async fn ask_plan(store: &RefusedPlanStore, base_url: &str) -> Result<Completion, String> {
        send_responses_with(
            store,
            &format!("{base_url}/api/accounts/oauth/token"),
            &plan_provider(base_url),
            "gpt-6.2-sol",
            Some("the frame"),
            "the transcript",
            None,
            &ReasoningRequest::default(),
        )
        .await
    }

    #[tokio::test]
    async fn a_refused_access_token_is_renewed_once_and_the_request_asked_again() {
        let (base_url, seen) = serve_plan(vec![
            ("401 Unauthorized", "application/json", PLAN_REFUSED_401),
            ("200 OK", "application/json", RENEWED_TOKENS),
            ("200 OK", SSE, PLAN_OK),
        ])
        .await;
        let store = RefusedPlanStore::new();
        let reply = ask_plan(&store, &base_url).await;
        assert_eq!(reply.map(|c| c.content), Ok(Some("Cleaned".to_string())));
        let requests = plan_requests(&seen);
        let lines: Vec<&str> = requests.iter().map(|r| r.line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "POST /responses",
                "POST /api/accounts/oauth/token",
                "POST /responses"
            ]
        );
        assert_eq!(
            requests[0].authorization.as_deref(),
            Some("Bearer access-old")
        );
        assert_eq!(
            requests[2].authorization.as_deref(),
            Some("Bearer access-new")
        );
        assert!(!store.was_expired());
        assert_eq!(
            store
                .session
                .lock()
                .unwrap()
                .as_ref()
                .map(|session| session.refresh_token.clone()),
            Some("refresh-new".to_string())
        );
    }

    #[tokio::test]
    async fn a_sign_in_refused_again_after_renewing_ends_as_expired() {
        let (base_url, seen) = serve_plan(vec![
            ("401 Unauthorized", "application/json", PLAN_REFUSED_401),
            ("200 OK", "application/json", RENEWED_TOKENS),
            ("401 Unauthorized", "application/json", PLAN_REFUSED_401),
        ])
        .await;
        let store = RefusedPlanStore::new();
        let error = ask_plan(&store, &base_url).await.expect_err("refused");
        assert!(error.starts_with("sign-in-expired:"), "{error}");
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, false),
            danywhere_core::post_process_failure::FailureReason::SignInExpired
        );
        assert!(store.was_expired(), "the sign-in ends");
        assert_eq!(plan_requests(&seen).len(), 3);
    }

    #[tokio::test]
    async fn a_dead_refresh_token_after_a_refusal_ends_the_sign_in() {
        let (base_url, seen) = serve_plan(vec![
            ("401 Unauthorized", "application/json", PLAN_REFUSED_401),
            ("400 Bad Request", "application/json", DEAD_REFRESH),
        ])
        .await;
        let store = RefusedPlanStore::new();
        let error = ask_plan(&store, &base_url).await.expect_err("refused");
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, false),
            danywhere_core::post_process_failure::FailureReason::SignInExpired,
            "{error}"
        );
        assert!(store.was_expired());
        assert_eq!(plan_requests(&seen).len(), 2);
    }

    #[tokio::test]
    async fn a_plan_that_may_not_be_used_is_not_renewed() {
        let (base_url, seen) = serve_plan(vec![(
            "403 Forbidden",
            "application/json",
            PLAN_NOT_ELIGIBLE_403,
        )])
        .await;
        let store = RefusedPlanStore::new();
        let error = ask_plan(&store, &base_url).await.expect_err("not eligible");
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, false),
            danywhere_core::post_process_failure::FailureReason::PlanNotEligible
        );
        assert_eq!(plan_requests(&seen).len(), 1, "no renewal");
        assert!(!store.was_expired());
    }

    // ---- DanyWhere: the local model (`local_llm`) -----------------------

    fn local_provider() -> PostProcessProvider {
        PostProcessProvider {
            supports_structured_output: true,
            ..provider(crate::local_llm::PROVIDER_ID, crate::local_llm::BASE_URL)
        }
    }

    // The ids in the catalog's order, the suggested one first; the frontend
    // takes names and sizes from `list_local_models`.
    #[tokio::test]
    async fn the_local_models_are_listed_without_starting_a_server() {
        let models = fetch_models(
            None,
            &local_provider(),
            String::new(),
            Duration::from_secs(1),
            &EffortMemory::new(),
        )
        .await
        .unwrap();
        let catalog: Vec<String> = crate::local_llm::catalog::models()
            .iter()
            .map(|model| model.id.to_string())
            .collect();
        assert_eq!(models, catalog);
        assert_eq!(models[0], "gemma-4-12b");
    }

    // No test sets up the local model (`local_llm::init`), so a request to
    // it says so instead of trying the stored port 0.
    #[tokio::test]
    async fn a_request_to_the_local_model_goes_through_its_server() {
        let error = send_chat_completion_with_schema(
            None,
            &local_provider(),
            String::new(),
            "gemma-4-12b",
            "<transcript>\nHallo\n</transcript>".to_string(),
            Some("Clean up.".to_string()),
            None,
            &ReasoningRequest::default(),
        )
        .await
        .unwrap_err();
        assert!(error.contains("not set up"), "{error}");
    }

    #[tokio::test]
    async fn the_warm_up_of_the_local_model_goes_through_its_server() {
        let error = send_warmup(
            None,
            &local_provider(),
            "",
            "gemma-4-12b",
            None,
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(error.contains("not set up"), "{error}");
    }
}

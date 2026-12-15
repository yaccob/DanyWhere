use super::*;
use crate::post_process_signin::loopback;
use crate::post_process_signin::sign_ins::SignIns;
use crate::post_process_signin::test_support::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

// --- the guards ------------------------------------------------------------

#[test]
fn the_copied_error_prefixes_are_the_ones_of_llm_client() {
    // OpenRouter's requests (`danywhere_llm::openrouter`) take the
    // core's prefix itself and keep no copy.
    assert_eq!(
        crate::llm_responses::STATUS_ERROR_PREFIX,
        danywhere_core::post_process_failure::STATUS_ERROR_PREFIX
    );
    assert_eq!(
        crate::llm_responses::TRUNCATED_ERROR_PREFIX,
        danywhere_core::post_process_failure::TRUNCATED_ERROR_PREFIX
    );
}

#[test]
fn the_model_is_the_first_free_one_or_the_paid_one() {
    let free = vec!["a:free".to_string(), "b:free".to_string()];
    assert_eq!(openrouter_model(None, true, &free), "a:free");
    assert_eq!(openrouter_model(None, true, &[]), "");
    assert_eq!(openrouter_model(None, false, &free), openrouter::PAID_MODEL);
    assert_eq!(openrouter_model(None, false, &[]), openrouter::PAID_MODEL);
}

/// Review of 2026-11-27, H1 and M1: the way decides, not the tier.
#[test]
fn the_intent_decides_the_model_whatever_the_tier() {
    let free = vec!["a:free".to_string(), "b:free".to_string()];
    let credit = Some(SignInIntent::Credit);
    let gratis = Some(SignInIntent::Free);
    assert_eq!(
        openrouter_model(credit, true, &free),
        openrouter::PAID_MODEL
    );
    assert_eq!(
        openrouter_model(credit, false, &free),
        openrouter::PAID_MODEL
    );
    assert_eq!(openrouter_model(credit, true, &[]), openrouter::PAID_MODEL);
    assert_eq!(openrouter_model(gratis, false, &free), "a:free");
    assert_eq!(openrouter_model(gratis, true, &free), "a:free");
    assert_eq!(openrouter_model(gratis, false, &[]), "");
    assert_eq!(
        serde_json::to_value([SignInIntent::Free, SignInIntent::Credit]).unwrap(),
        json!(["free", "credit"])
    );
}

#[test]
fn the_debug_text_of_an_openrouter_sign_in_hides_the_key() {
    let signed_in = OpenRouterSignedIn {
        key: NEW_KEY.to_string(),
        state: OpenRouterState {
            info: KeyInfo {
                free_tier: true,
                limit_usd: Some(10.0),
                usage_usd: 0.0,
                label: None,
                limit_remaining_usd: None,
                free_requests_remaining: None,
            },
            free_models: vec!["a:free".to_string()],
            model: "a:free".to_string(),
            intent: None,
        },
    };
    let text = format!("{signed_in:?}");
    assert!(!text.contains(NEW_KEY), "{text}");
    assert!(text.contains("a:free"), "{text}");
}

// --- OpenRouter --------------------------------------------------------------

#[tokio::test]
async fn an_openrouter_sign_in_exchanges_the_code_and_stores_key_and_free_models() {
    let (base, seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .expect("the sign-in starts");
    assert!(
        auth_url.starts_with(openrouter::AUTHORIZE_URL),
        "{auth_url}"
    );
    assert_eq!(*host.opened.lock().unwrap(), vec![auth_url.clone()]);
    assert_eq!(sign_ins.in_progress(), Some(SignInProvider::Openrouter));

    let status = play_browser(&auth_url, "callback_url", &[("code", "code-123")])
        .await
        .unwrap();
    assert_eq!(status.as_u16(), 200);

    let event = next_event(&mut events).await;
    assert_eq!(
        event,
        SignInFinished {
            provider: SignInProvider::Openrouter,
            ok: true,
            error: None,
            free_tier: Some(true),
        }
    );
    let stored = host.openrouter.lock().unwrap().take().expect("stored");
    assert_eq!(stored.key, NEW_KEY);
    let expected = openrouter::choose_free_models(
        &serde_json::from_str(STORED_MODELS).unwrap(),
        true,
        openrouter::MAX_FALLBACK_MODELS,
    );
    assert!(!expected.is_empty());
    assert_eq!(stored.state.free_models, expected);
    assert_eq!(stored.state.model, expected[0]);
    assert!(stored.state.info.free_tier);
    assert_eq!(stored.state.info.limit_usd, Some(10.0));

    // The code went with the verifier whose challenge the page carried.
    let exchange = seen
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.line == "POST /api/v1/auth/keys")
        .cloned()
        .expect("the code was exchanged");
    let body: Value = serde_json::from_str(&exchange.body).unwrap();
    assert_eq!(body["code"], "code-123");
    let verifier = body["code_verifier"].as_str().unwrap().to_string();
    assert_eq!(
        loopback::Pkce::from_verifier(verifier).challenge,
        query_of(&auth_url)["code_challenge"]
    );
    assert_eq!(sign_ins.in_progress(), None);
    assert!(sign_ins.reopen(host.as_ref()).is_err());
}

#[tokio::test]
async fn an_openrouter_account_with_credit_gets_the_paid_model() {
    let (base, _seen) = serve(openrouter_handler(false, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "callback_url", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok, "{event:?}");
    assert_eq!(event.free_tier, Some(false));
    let stored = host.openrouter.lock().unwrap().take().expect("stored");
    assert_eq!(stored.state.model, openrouter::PAID_MODEL);
    assert!(!stored.state.info.free_tier);
}

#[tokio::test]
async fn without_openrouters_model_list_the_preferred_free_models_are_tried() {
    let (base, _seen) = serve(openrouter_handler(true, "503 Service Unavailable")).await;
    let client = token_client().unwrap();
    let state = openrouter_state(&client, &base, NEW_KEY, None)
        .await
        .expect("the key info is enough");
    // Those of the preferred ones that take a schema; ERNIE 5.5 Flash
    // is no longer among them (2026-12-07).
    assert_eq!(state.free_models, vec![PARTICLE, NEMOTRON]);
    assert_eq!(
        state.free_models,
        openrouter::free_models_without_the_list()
    );
    assert_eq!(state.model, PARTICLE);
}

#[tokio::test]
async fn a_refused_openrouter_exchange_ends_the_sign_in_as_refused() {
    let (base, _seen) = serve(failing_handler("403 Forbidden")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "callback_url", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(!event.ok);
    assert_eq!(event.error, Some(SignInFailure::Refused));
    assert!(host.openrouter.lock().unwrap().is_none());
}

// --- ChatGPT -----------------------------------------------------------------

#[tokio::test]
async fn a_first_chatgpt_sign_in_registers_saves_the_client_and_stores_the_session() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let (base, seen) = serve(chatgpt_handler(nonce.clone(), PLAN_SCOPES)).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    let query = query_of(&auth_url);
    assert!(auth_url.starts_with(chatgpt::AUTHORIZE), "{auth_url}");
    assert_eq!(query["client_id"], chatgpt::DYNAMIC_CLIENT);
    assert_eq!(query["ext_agent_host_id"], HOST_ID);
    assert!(query["redirect_uri"].starts_with("http://127.0.0.1:"));
    *nonce.lock().unwrap() = query["nonce"].clone();

    play_browser(
        &auth_url,
        "redirect_uri",
        &[("code", "code-9"), ("client_id", ISSUED)],
    )
    .await
    .unwrap();
    let event = next_event(&mut events).await;
    assert_eq!(
        event,
        SignInFinished {
            provider: SignInProvider::Chatgpt,
            ok: true,
            error: None,
            free_tier: None,
        }
    );
    assert_eq!(
        *host.calls.lock().unwrap(),
        vec!["identity", "save_client_id", "store_chatgpt"]
    );
    assert_eq!(*host.saved_client_ids.lock().unwrap(), vec![ISSUED]);
    let session = host.chatgpt.lock().unwrap().clone().expect("stored");
    assert_eq!(session.client_id, ISSUED);
    assert_eq!(session.access_token, "access-1");
    assert_eq!(session.refresh_token, "refresh-1");
    let token = seen.lock().unwrap()[0].clone();
    let form = query_of(&format!("http://x/?{}", token.body));
    assert_eq!(form["client_id"], ISSUED);
    assert_eq!(form["code"], "code-9");
    assert_eq!(form["redirect_uri"], query["redirect_uri"]);
}

#[tokio::test]
async fn the_issued_client_id_is_saved_even_when_the_exchange_fails() {
    let (base, _seen) = serve(failing_handler("500 Internal Server Error")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    play_browser(
        &auth_url,
        "redirect_uri",
        &[("code", "c"), ("client_id", ISSUED)],
    )
    .await
    .unwrap();
    let event = next_event(&mut events).await;
    assert!(!event.ok);
    assert_eq!(event.error, Some(SignInFailure::Refused), "{event:?}");
    assert_eq!(*host.saved_client_ids.lock().unwrap(), vec![ISSUED]);
    assert!(host.chatgpt.lock().unwrap().is_none());
}

#[tokio::test]
async fn a_later_chatgpt_sign_in_uses_the_saved_client() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let (base, _seen) = serve(chatgpt_handler(nonce.clone(), PLAN_SCOPES)).await;
    let (host, mut events) = fake_host(Some(ISSUED), false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    let query = query_of(&auth_url);
    assert_eq!(query["client_id"], ISSUED);
    *nonce.lock().unwrap() = query["nonce"].clone();
    play_browser(&auth_url, "redirect_uri", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok, "{event:?}");
    assert!(host.saved_client_ids.lock().unwrap().is_empty());
    assert_eq!(
        host.chatgpt
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.client_id.clone()),
        Some(ISSUED.to_string())
    );
}

#[tokio::test]
async fn a_chatgpt_sign_in_without_plan_usage_is_not_eligible() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let (base, _seen) = serve(chatgpt_handler(
        nonce.clone(),
        "openid profile email offline_access",
    ))
    .await;
    let (host, mut events) = fake_host(Some(ISSUED), false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    *nonce.lock().unwrap() = query_of(&auth_url)["nonce"].clone();
    play_browser(&auth_url, "redirect_uri", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(!event.ok);
    assert_eq!(event.error, Some(SignInFailure::NotEligible));
    assert!(host.chatgpt.lock().unwrap().is_none());
}

// --- review of 2026-11-27, M3: a client OpenAI no longer knows ------------

#[tokio::test]
async fn a_new_registration_for_a_dead_client_is_taken_and_saved() {
    let nonce = Arc::new(Mutex::new(String::new()));
    let (base, seen) = serve(chatgpt_handler(nonce.clone(), PLAN_SCOPES)).await;
    let (host, event) = chatgpt_sign_in_with(
        Some(ISSUED),
        Some(nonce),
        &base,
        &[("code", "c"), ("client_id", "oaiapp_issued_anew")],
    )
    .await;
    assert!(event.ok, "{event:?}");
    assert_eq!(
        *host.saved_client_ids.lock().unwrap(),
        vec!["oaiapp_issued_anew"]
    );
    let session = host.chatgpt.lock().unwrap().clone().expect("stored");
    assert_eq!(session.client_id, "oaiapp_issued_anew");
    let form = query_of(&format!("http://x/?{}", seen.lock().unwrap()[0].body));
    assert_eq!(form["client_id"], "oaiapp_issued_anew");
}

#[tokio::test]
async fn a_client_the_exchange_refuses_is_forgotten() {
    let refused = json!({"error": "invalid_client"}).to_string();
    let (base, _seen) = serve(Arc::new(move |_| {
        ("401 Unauthorized".to_string(), refused.clone())
    }))
    .await;
    let (host, event) = chatgpt_sign_in_with(Some(ISSUED), None, &base, &[("code", "c")]).await;
    assert_eq!(event.error, Some(SignInFailure::Refused));
    assert!(host.calls.lock().unwrap().contains(&"forget_client"));
    // Another refusal keeps it.
    let (base, _seen) = serve(failing_handler("500 Internal Server Error")).await;
    let (host, _event) = chatgpt_sign_in_with(Some(ISSUED), None, &base, &[("code", "c")]).await;
    assert!(!host.calls.lock().unwrap().contains(&"forget_client"));
}

// --- review of 2026-11-27: codes, never the error's text (N5, N17) --------

/// The event's `error` as the frontend reads it.
fn error_code(event: &SignInFinished) -> Value {
    serde_json::to_value(event.error).unwrap()
}

#[tokio::test]
async fn a_refused_exchange_reports_its_code_and_nothing_of_the_answer() {
    let answer = json!({
        "error": {"message": "No auth credentials found", "code": 401,
                  "metadata": {"user_id": "user_2abcSecretId"}},
        "hint": "sk-or-v1-leaked-key-fragment"
    })
    .to_string();
    let (base, _seen) = serve(Arc::new(move |_| {
        ("401 Unauthorized".to_string(), answer.clone())
    }))
    .await;
    let (host, event) = openrouter_sign_in_against(&base).await;
    assert!(!event.ok);
    assert_eq!(error_code(&event), json!("refused"));
    // Every field the frontend gets (`app_events::wire` sends them all).
    let sent = format!("{event:?}");
    assert!(!sent.contains("user_2abcSecretId"), "{sent}");
    assert!(!sent.contains("sk-or-v1-leaked"), "{sent}");
    assert!(host.openrouter.lock().unwrap().is_none());
}

#[tokio::test]
async fn an_unreachable_provider_reports_unreachable() {
    // Nobody listens there.
    let (_host, event) = openrouter_sign_in_against("http://127.0.0.1:9").await;
    assert!(!event.ok);
    assert_eq!(error_code(&event), json!("unreachable"));
}

#[tokio::test]
async fn a_chatgpt_answer_that_cannot_be_trusted_reports_failed() {
    // The ID token carries no nonce of this attempt.
    let nonce = Arc::new(Mutex::new("another-attempts-nonce".to_string()));
    let (base, _seen) = serve(chatgpt_handler(nonce, PLAN_SCOPES)).await;
    let (host, mut events) = fake_host(Some(ISSUED), false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "redirect_uri", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(!event.ok);
    assert_eq!(error_code(&event), json!("failed"));
    assert!(host.chatgpt.lock().unwrap().is_none());
}

/// OpenRouter on the free tier whose model list has no free model that
/// takes structured outputs.
fn no_free_model_handler() -> Handler {
    Arc::new(move |seen: &Seen| match seen.line.as_str() {
        "POST /api/v1/auth/keys" => (
            "200 OK".to_string(),
            json!({"key": NEW_KEY, "user_id": "user_test"}).to_string(),
        ),
        "GET /api/v1/key" => ("200 OK".to_string(), key_info_body(true)),
        "GET /api/v1/models" => ("200 OK".to_string(), json!({"data": []}).to_string()),
        _ => ("404 Not Found".to_string(), "{}".to_string()),
    })
}

#[tokio::test]
async fn without_a_usable_free_model_the_sign_in_fails_with_its_own_code() {
    let (base, _seen) = serve(no_free_model_handler()).await;
    let (host, event) = openrouter_sign_in_against(&base).await;
    assert!(!event.ok, "{event:?}");
    assert_eq!(error_code(&event), json!("no_free_model"));
    assert!(
        host.openrouter.lock().unwrap().is_none(),
        "no key without a model stored"
    );
}

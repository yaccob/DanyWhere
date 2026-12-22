use super::*;
use crate::post_process_signin::test_support::*;
use serde_json::json;

#[test]
fn the_real_endpoints_are_openrouter_and_openai() {
    let real = Endpoints::real();
    assert_eq!(real.openrouter_base, openrouter::DEFAULT_BASE);
    assert_eq!(real.chatgpt_token_url, chatgpt::TOKEN);
    assert_eq!(SIGN_IN_TIMEOUT, Duration::from_secs(1800));
}

// The whole event's JSON: `app_events`' test of `wire`.
#[test]
fn the_provider_and_the_failure_read_as_the_frontend_expects() {
    assert_eq!(
        serde_json::to_value(SignInProvider::Chatgpt).unwrap(),
        json!("chatgpt")
    );
    let codes = [
        SignInFailure::Cancelled,
        SignInFailure::TimedOut,
        SignInFailure::Denied,
        SignInFailure::NotEligible,
        SignInFailure::NoFreeModel,
        SignInFailure::Unreachable,
        SignInFailure::Refused,
        SignInFailure::Failed,
    ];
    assert_eq!(
        serde_json::to_value(codes).unwrap(),
        json!([
            "cancelled",
            "timed_out",
            "denied",
            "not_eligible",
            "no_free_model",
            "unreachable",
            "refused",
            "failed"
        ])
    );
}

#[tokio::test]
async fn a_client_refused_in_the_browser_is_forgotten() {
    let (base, _seen) = serve(failing_handler("500 Internal Server Error")).await;
    let (host, event) = chatgpt_sign_in_with(
        Some(ISSUED),
        None,
        &base,
        &[
            ("error", "invalid_client"),
            ("error_description", "Unknown client"),
        ],
    )
    .await;
    assert_eq!(event.error, Some(SignInFailure::Denied));
    assert!(
        host.calls.lock().unwrap().contains(&"forget_client"),
        "{:?}",
        host.calls.lock().unwrap()
    );
    assert_eq!(*host.client_id.lock().unwrap(), None);
}

#[tokio::test]
async fn a_refusal_in_the_browser_ends_the_sign_in_as_denied() {
    let (base, seen) = serve(failing_handler("500 Internal Server Error")).await;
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
    play_browser(&auth_url, "redirect_uri", &[("error", "access_denied")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(!event.ok);
    assert_eq!(event.error, Some(SignInFailure::Denied));
    assert!(lines(&seen).is_empty(), "nothing was exchanged");
}

// --- the window comes back when the browser does (sidecar qa
// 2026-11-29_2005_auftrag-openrouter-registrierung, D) -------------------

/// How often the sign-in brought DanyWhere's window to the front.
fn fronted(host: &FakeHost) -> u32 {
    *host.fronted.lock().unwrap()
}

#[tokio::test]
async fn a_callback_with_a_code_brings_the_window_to_the_front() {
    let (base, _seen) = serve(openrouter_handler(true, "200 OK")).await;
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
    assert_eq!(fronted(&host), 0, "not while the browser is open");
    play_browser(&auth_url, "callback_url", &[("code", "code-123")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok);
    assert_eq!(fronted(&host), 1);
}

#[tokio::test]
async fn a_refusal_in_the_browser_brings_the_window_to_the_front() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "callback_url", &[("error", "access_denied")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert_eq!(event.error, Some(SignInFailure::Denied));
    assert_eq!(fronted(&host), 1);
}

#[tokio::test]
async fn a_refused_exchange_after_the_callback_brings_the_window_to_the_front() {
    let (base, _seen) = serve(failing_handler("500 Internal Server Error")).await;
    let (host, event) = openrouter_sign_in_against(&base).await;
    assert!(!event.ok);
    assert_eq!(fronted(&host), 1);
}

#[tokio::test]
async fn cancelling_leaves_the_window_where_it_is() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .unwrap();
    sign_ins.cancel();
    let event = next_event(&mut events).await;
    assert_eq!(event.error, Some(SignInFailure::Cancelled));
    assert_eq!(fronted(&host), 0);
}

#[tokio::test]
async fn a_sign_in_that_times_out_leaves_the_window_where_it_is() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            Duration::from_millis(300),
        )
        .unwrap();
    let event = next_event(&mut events).await;
    assert_eq!(event.error, Some(SignInFailure::TimedOut));
    assert_eq!(fronted(&host), 0);
}

// --- one sign-in at a time ---------------------------------------------------

#[tokio::test]
async fn cancelling_ends_the_sign_in_as_cancelled() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .unwrap();
    sign_ins.cancel();
    let event = next_event(&mut events).await;
    assert_eq!(
        event,
        SignInFinished {
            provider: SignInProvider::Openrouter,
            ok: false,
            error: Some(SignInFailure::Cancelled),
            free_tier: None,
        }
    );
    assert_eq!(sign_ins.in_progress(), None);
    assert!(sign_ins.reopen(host.as_ref()).is_err());
}

#[tokio::test]
async fn a_sign_in_without_callback_times_out() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            Duration::from_millis(300),
        )
        .unwrap();
    let event = next_event(&mut events).await;
    assert_eq!(event.provider, SignInProvider::Chatgpt);
    assert!(!event.ok);
    assert_eq!(event.error, Some(SignInFailure::TimedOut));
    assert_eq!(sign_ins.in_progress(), None);
}

#[tokio::test]
async fn a_second_start_replaces_the_first_without_an_event_for_it() {
    let (base, _seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let first = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    let second = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(&base, &base),
            WAIT,
        )
        .unwrap();
    assert_ne!(first, second);
    // The first one's port only says to go on in the newer tab.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (status, body) = browser_page(&first, "callback_url", &[("code", "c")])
        .await
        .expect("the first sign-in's port answers");
    assert_eq!(status, 200);
    assert!(body.contains("Go on in the newer tab."), "{body}");
    play_browser(&second, "callback_url", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok, "{event:?}");
    no_more_events(&mut events).await;
    assert_eq!(sign_ins.in_progress(), None);
}

#[tokio::test]
async fn reopening_opens_the_same_page_again() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .unwrap();
    assert_eq!(sign_ins.reopen(host.as_ref()), Ok(auth_url.clone()));
    assert_eq!(
        *host.opened.lock().unwrap(),
        vec![auth_url.clone(), auth_url]
    );
    assert_eq!(sign_ins.in_progress(), Some(SignInProvider::Openrouter));
    sign_ins.cancel();
    let _ = next_event(&mut events).await;
}

#[tokio::test]
async fn without_a_sign_in_reopening_fails_and_cancelling_does_nothing() {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    assert!(sign_ins.reopen(host.as_ref()).is_err());
    sign_ins.cancel();
    no_more_events(&mut events).await;
    assert!(host.opened.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_browser_that_cannot_open_leaves_no_sign_in() {
    let (host, mut events) = fake_host(None, true);
    let sign_ins = SignIns::default();
    let started = sign_ins.start(
        SignInProvider::Openrouter,
        page(),
        None,
        host.clone(),
        endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
        WAIT,
    );
    let error = started.expect_err("no browser, no sign-in");
    assert_eq!(error, SignInFailure::Failed);
    assert_eq!(sign_ins.in_progress(), None);
    no_more_events(&mut events).await;
}

#[tokio::test]
async fn a_failed_start_returns_a_failure_code_and_logs_the_reason() {
    danywhere_core::log_capture::start();
    let before = danywhere_core::log_capture::mine_with_level().len();
    let (host, mut events) = fake_host(None, true);
    let sign_ins = SignIns::default();
    let error = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .expect_err("no browser, no sign-in");
    assert_eq!(error, SignInFailure::Failed);
    assert_eq!(serde_json::to_value(error).unwrap(), json!("failed"));
    let lines = danywhere_core::log_capture::mine_with_level().split_off(before);
    assert!(
        lines
            .iter()
            .any(|(level, line)| *level == log::Level::Warn && line.contains("no browser")),
        "expected a warning naming the reason, got: {lines:?}"
    );
    assert_eq!(sign_ins.in_progress(), None);
    no_more_events(&mut events).await;
}

#[tokio::test]
async fn an_unreachable_start_returns_unreachable_and_logs_the_reason() {
    danywhere_core::log_capture::start();
    for (reason, marker) in [
        (
            "HTTP request failed (kind: connect, url: https://auth.openai.com/api/accounts/authorize): dns error",
            "dns error",
        ),
        (
            "HTTP request failed (kind: timeout, url: https://auth.openai.com/api/accounts/authorize): timed out",
            "timed out",
        ),
    ] {
        let before = danywhere_core::log_capture::mine_with_level().len();
        let (host, mut events) = fake_host(None, false);
        *host.identity_error.lock().unwrap() = Some(reason.to_string());
        let sign_ins = SignIns::default();
        let error = sign_ins
            .start(
                SignInProvider::Chatgpt,
                page(),
                None,
                host.clone(),
                endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
                WAIT,
            )
            .expect_err("unreachable provider fails start");
        assert_eq!(error, SignInFailure::Unreachable);
        assert_eq!(serde_json::to_value(error).unwrap(), json!("unreachable"));
        let lines = danywhere_core::log_capture::mine_with_level().split_off(before);
        assert!(
            lines
                .iter()
                .any(|(level, line)| *level == log::Level::Warn && line.contains(marker)),
            "expected warning with {marker:?}, got: {lines:?}"
        );
        no_more_events(&mut events).await;
    }
}

#[tokio::test]
async fn a_refused_start_returns_refused_and_leaves_answer_words_out_of_the_log() {
    danywhere_core::log_capture::start();
    let before = danywhere_core::log_capture::mine_with_level().len();
    let (host, mut events) = fake_host(None, false);
    *host.identity_error.lock().unwrap() = Some(
        r#"API request failed with status 503 Service Unavailable: {"error":{"message":"secret provider text"}}"#
            .to_string(),
    );
    let sign_ins = SignIns::default();
    let error = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .expect_err("refused start fails");
    assert_eq!(error, SignInFailure::Refused);
    assert_eq!(serde_json::to_value(error).unwrap(), json!("refused"));
    let lines = danywhere_core::log_capture::mine_with_level().split_off(before);
    assert!(
        lines.iter().any(|(level, line)| *level == log::Level::Warn
            && line.contains("503 Service Unavailable")
            && !line.contains("secret provider text")),
        "expected status without body words, got: {lines:?}"
    );
    no_more_events(&mut events).await;
}

#[tokio::test]
async fn a_failed_start_never_logs_keys_tokens_or_callback_parameters() {
    danywhere_core::log_capture::start();
    let before = danywhere_core::log_capture::mine_with_level().len();
    let (host, mut events) = fake_host(None, false);
    *host.open_error.lock().unwrap() = Some(
        "failed to open https://openrouter.ai/auth?callback_url=http%3A%2F%2Flocalhost%3A43210%2Fcallback&state=secret_state_123 Bearer top-secret-token sk-or-v1-secretkey123456"
            .to_string(),
    );
    let sign_ins = SignIns::default();
    let error = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints("http://127.0.0.1:9", "http://127.0.0.1:9"),
            WAIT,
        )
        .expect_err("browser failure");
    assert_eq!(error, SignInFailure::Failed);
    assert_eq!(serde_json::to_value(error).unwrap(), json!("failed"));
    let lines = danywhere_core::log_capture::mine_with_level().split_off(before);
    let logged = lines
        .iter()
        .find(|(level, line)| {
            *level == log::Level::Warn && line.contains("https://openrouter.ai/auth")
        })
        .map(|(_, line)| line.as_str())
        .unwrap_or_else(|| panic!("expected warning naming the host, got: {lines:?}"));
    for secret in [
        "43210",
        "secret_state_123",
        "top-secret-token",
        "secretkey123456",
    ] {
        assert!(!logged.contains(secret), "leaked {secret:?} in {logged}");
    }
    no_more_events(&mut events).await;
}

// --- the tab of a try that is over ------------------------------------------

/// How often the sign-in stored a key or a session.
fn stored(host: &FakeHost) -> usize {
    host.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|call| call.starts_with("store_"))
        .count()
}

/// Starts an OpenRouter sign-in against `base` with `timeout`.
fn start_openrouter(
    sign_ins: &SignIns,
    host: &Arc<FakeHost>,
    base: &str,
    timeout: Duration,
) -> String {
    sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(base, base),
            timeout,
        )
        .unwrap()
}

/// The tab of `auth_url` calls back with a code that looks valid: the
/// page it gets.
async fn old_tab(auth_url: &str) -> String {
    let (status, body) = browser_page(auth_url, "callback_url", &[("code", "valid-looking")])
        .await
        .expect("the old try's port answers");
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("valid-looking"), "{body}");
    body
}

#[tokio::test]
async fn the_tab_of_a_replaced_try_says_to_go_on_in_the_newer_one_and_signs_nobody_in() {
    let (base, seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let first = start_openrouter(&sign_ins, &host, &base, WAIT);
    let second = start_openrouter(&sign_ins, &host, &base, WAIT);

    let body = old_tab(&first).await;
    assert!(body.contains("Go on in the newer tab."), "{body}");
    // Nothing exchanged, stored or told.
    no_more_events(&mut events).await;
    assert!(lines(&seen).is_empty(), "{:?}", lines(&seen));
    assert_eq!(stored(&host), 0);
    assert_eq!(sign_ins.in_progress(), Some(SignInProvider::Openrouter));

    // The newer try still signs in.
    play_browser(&second, "callback_url", &[("code", "c2")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    assert!(event.ok, "{event:?}");
    assert_eq!(
        lines(&seen)
            .iter()
            .filter(|line| *line == "POST /api/v1/auth/keys")
            .count(),
        1
    );
    assert_eq!(stored(&host), 1);
    no_more_events(&mut events).await;
}

#[tokio::test]
async fn the_tab_of_a_try_that_signed_in_says_so_when_it_is_reloaded() {
    let (base, seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = start_openrouter(&sign_ins, &host, &base, WAIT);
    play_browser(&auth_url, "callback_url", &[("code", "c1")])
        .await
        .unwrap();
    assert!(next_event(&mut events).await.ok);
    let exchanged = lines(&seen).len();

    // Reload, with the same code and state.
    let body = old_tab(&auth_url).await;
    assert!(body.contains("This sign-in is done."), "{body}");
    no_more_events(&mut events).await;
    assert_eq!(lines(&seen).len(), exchanged, "nothing asked again");
    assert_eq!(stored(&host), 1);
    assert_eq!(*host.fronted.lock().unwrap(), 1);
}

#[tokio::test]
async fn the_tab_of_a_cancelled_try_says_it_has_ended_and_a_newer_try_still_signs_in() {
    let (base, seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let cancelled = start_openrouter(&sign_ins, &host, &base, WAIT);
    sign_ins.cancel();
    assert_eq!(
        next_event(&mut events).await.error,
        Some(SignInFailure::Cancelled)
    );

    let newer = start_openrouter(&sign_ins, &host, &base, WAIT);
    let body = old_tab(&cancelled).await;
    assert!(body.contains("This sign-in has ended."), "{body}");
    no_more_events(&mut events).await;
    assert!(lines(&seen).is_empty(), "{:?}", lines(&seen));
    assert_eq!(stored(&host), 0);

    play_browser(&newer, "callback_url", &[("code", "c2")])
        .await
        .unwrap();
    assert!(next_event(&mut events).await.ok);
    assert_eq!(stored(&host), 1);
}

#[tokio::test]
async fn the_tab_of_a_try_out_of_time_says_it_has_ended_and_a_newer_try_still_signs_in() {
    let (base, seen) = serve(openrouter_handler(true, "200 OK")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let late = start_openrouter(&sign_ins, &host, &base, Duration::from_millis(300));
    assert_eq!(
        next_event(&mut events).await.error,
        Some(SignInFailure::TimedOut)
    );

    let body = old_tab(&late).await;
    assert!(body.contains("This sign-in has ended."), "{body}");
    no_more_events(&mut events).await;
    assert!(lines(&seen).is_empty(), "{:?}", lines(&seen));

    let newer = start_openrouter(&sign_ins, &host, &base, WAIT);
    play_browser(&newer, "callback_url", &[("code", "c2")])
        .await
        .unwrap();
    assert!(next_event(&mut events).await.ok);
    assert_eq!(stored(&host), 1);
}

#[tokio::test]
async fn the_tab_of_a_try_whose_exchange_failed_says_it_has_ended() {
    let (base, _seen) = serve(failing_handler("500 Internal Server Error")).await;
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = start_openrouter(&sign_ins, &host, &base, WAIT);
    play_browser(&auth_url, "callback_url", &[("code", "c1")])
        .await
        .unwrap();
    assert!(!next_event(&mut events).await.ok);
    let body = old_tab(&auth_url).await;
    assert!(body.contains("This sign-in has ended."), "{body}");
    no_more_events(&mut events).await;
}

#[tokio::test]
async fn a_try_replaced_while_its_code_is_exchanged_stores_nothing_and_its_tab_says_so() {
    let sign_ins = SignIns::default();
    let (host, mut events) = fake_host(None, false);
    let newer: Arc<Mutex<Option<String>>> = Arc::default();
    let base_of_fake: Arc<Mutex<String>> = Arc::default();
    // The fake's exchange starts the newer try while the first one waits
    // for its answer.
    let handler: Handler = {
        let (sign_ins, host) = (sign_ins.clone(), host.clone());
        let (newer, base_of_fake) = (newer.clone(), base_of_fake.clone());
        let openrouter = openrouter_handler(true, "200 OK");
        Arc::new(move |seen: &Seen| {
            if seen.line == "POST /api/v1/auth/keys" {
                let mut newer = newer.lock().unwrap();
                if newer.is_none() {
                    let base = base_of_fake.lock().unwrap().clone();
                    *newer = Some(start_openrouter(&sign_ins, &host, &base, WAIT));
                }
            }
            openrouter(seen)
        })
    };
    let (base, seen) = serve(handler).await;
    *base_of_fake.lock().unwrap() = base.clone();

    let first = start_openrouter(&sign_ins, &host, &base, WAIT);
    play_browser(&first, "callback_url", &[("code", "c1")])
        .await
        .unwrap();
    // The first try's port is kept once it is over.
    let body = old_tab(&first).await;
    assert!(body.contains("Go on in the newer tab."), "{body}");
    assert_eq!(stored(&host), 0);
    no_more_events(&mut events).await;
    assert_eq!(sign_ins.in_progress(), Some(SignInProvider::Openrouter));

    let newer = newer.lock().unwrap().clone().expect("the newer try began");
    play_browser(&newer, "callback_url", &[("code", "c2")])
        .await
        .unwrap();
    assert!(next_event(&mut events).await.ok);
    assert_eq!(stored(&host), 1);
    assert_eq!(
        lines(&seen)
            .iter()
            .filter(|line| *line == "POST /api/v1/auth/keys")
            .count(),
        2
    );
    no_more_events(&mut events).await;
}

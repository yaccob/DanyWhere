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
    // The first one's listener closes.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        play_browser(&first, "callback_url", &[("code", "c")])
            .await
            .is_err(),
        "the first sign-in still listens"
    );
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
    assert!(error.contains("no browser"), "{error}");
    assert_eq!(sign_ins.in_progress(), None);
    no_more_events(&mut events).await;
}

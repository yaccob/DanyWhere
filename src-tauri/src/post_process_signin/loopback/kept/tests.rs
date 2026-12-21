use super::super::{CallbackHost, CallbackPage, CallbackSpec, PendingSignIn, Pkce};
use super::*;
use crate::post_process_signin::SignInFlow;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;

struct Flow(CallbackHost);

impl SignInFlow for Flow {
    fn callback(&self) -> CallbackSpec {
        CallbackSpec {
            host: self.0,
            path: "/callback",
        }
    }

    fn authorize_url(&self, redirect_uri: &str, state: &str, _pkce: &Pkce) -> String {
        format!("https://provider.example/authorize?redirect_uri={redirect_uri}&state={state}")
    }
}

/// A clock the test moves.
struct TestClock(Mutex<Instant>);

impl TestClock {
    fn new() -> Arc<TestClock> {
        Arc::new(TestClock(Mutex::new(Instant::now())))
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
}

fn texts() -> OldTabTexts {
    OldTabTexts {
        replaced: "Earlier try: go on in the newer tab.".to_string(),
        signed_in: "Signed in already.".to_string(),
        ended: "This sign-in has ended.".to_string(),
        language: "en".to_string(),
        rtl: false,
    }
}

/// A try that was cancelled at once: its port, still bound, and its state.
fn cancelled_try(host: CallbackHost) -> (Leftover, u16, String) {
    let pending = PendingSignIn::start(
        &Flow(host),
        CallbackPage {
            success: "Connected.".to_string(),
            failure: "Failed.".to_string(),
        },
    )
    .expect("listener starts");
    let url = reqwest::Url::parse(pending.auth_url()).unwrap();
    let state = url
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .unwrap();
    let port = reqwest::Url::parse(pending.redirect_uri())
        .unwrap()
        .port()
        .unwrap();
    let (waited, leftover) = pending.wait_keeping(Duration::from_secs(10), &AtomicBool::new(true));
    assert_eq!(waited.unwrap_err(), super::super::SignInError::Cancelled);
    (leftover, port, state)
}

fn v4(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// One GET as a browser sends it: the status and the body.
fn get(port: u16, target: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(&v4(port), Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\n\r\n"
    )?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let status = answer
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let body = answer
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    Ok((status, body))
}

/// Whether nothing listens on `port` any more (within two seconds, for the
/// thread that answers).
fn closes(port: u16) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        if TcpStream::connect_timeout(&v4(port), Duration::from_millis(500)).is_err() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn a_port_that_is_not_kept_closes_as_before() {
    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    drop(leftover);
    assert!(closes(port));
}

#[test]
fn a_kept_port_answers_every_request_with_its_page_and_gives_nothing_away() {
    let kept = KeptPorts::default();
    let (leftover, port, state) = cancelled_try(CallbackHost::Localhost);
    kept.keep(leftover, TryEnded::Replaced, &texts());
    for target in [
        format!("/callback?code=valid-looking-code&state={state}"),
        "/callback?error=access_denied".to_string(),
        "/favicon.ico".to_string(),
        "/".to_string(),
    ] {
        let (status, body) = get(port, &target).expect("the kept port answers");
        assert_eq!(status, 200, "{target}");
        assert!(
            body.contains("Earlier try: go on in the newer tab."),
            "{body}"
        );
        assert!(!body.contains("valid-looking-code"), "{body}");
        assert!(!body.contains(&state), "{body}");
        assert!(!body.contains(&port.to_string()), "{body}");
        assert!(!body.contains("127.0.0.1"), "{body}");
        assert!(!body.contains("localhost"), "{body}");
    }
}

#[test]
fn each_ending_has_its_own_text() {
    let kept = KeptPorts::default();
    for (ended, text) in [
        (TryEnded::Replaced, "Earlier try: go on in the newer tab."),
        (TryEnded::SignedIn, "Signed in already."),
        (TryEnded::Ended, "This sign-in has ended."),
    ] {
        let (leftover, port, state) = cancelled_try(CallbackHost::Ip127);
        kept.keep(leftover, ended, &texts());
        let (status, body) = get(port, &format!("/callback?code=c&state={state}")).unwrap();
        assert_eq!(status, 200);
        assert!(body.contains(text), "{ended:?}: {body}");
    }
}

#[test]
fn the_page_has_the_apps_language_and_its_direction() {
    let kept = KeptPorts::default();
    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    let arabic = OldTabTexts {
        ended: "انتهى تسجيل الدخول هذا.".to_string(),
        language: "ar".to_string(),
        rtl: true,
        ..texts()
    };
    kept.keep(leftover, TryEnded::Ended, &arabic);
    let (_, body) = get(port, "/callback").unwrap();
    assert!(body.contains("<html lang=\"ar\" dir=\"rtl\">"), "{body}");
    assert!(body.contains("انتهى تسجيل الدخول هذا."), "{body}");

    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    let chinese = OldTabTexts {
        language: "zh-TW".to_string(),
        ..texts()
    };
    kept.keep(leftover, TryEnded::Ended, &chinese);
    let (_, body) = get(port, "/callback").unwrap();
    assert!(body.contains("<html lang=\"zh-TW\">"), "{body}");

    // A language that isn't a tag is left out rather than written.
    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    let odd = OldTabTexts {
        language: "en\" onload=\"x".to_string(),
        ..texts()
    };
    kept.keep(leftover, TryEnded::Ended, &odd);
    let (_, body) = get(port, "/callback").unwrap();
    assert!(body.contains("<html><head>"), "{body}");
}

#[test]
fn at_most_max_kept_ports_are_kept_and_the_oldest_goes_first() {
    let kept = KeptPorts::with_clock(TestClock::new());
    let mut ports = Vec::new();
    for _ in 0..=MAX_KEPT {
        let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
        kept.keep(leftover, TryEnded::Replaced, &texts());
        ports.push(port);
    }
    assert_eq!(kept.count(), MAX_KEPT);
    assert!(closes(ports[0]), "the oldest port must close");
    for &port in &ports[1..] {
        assert_eq!(get(port, "/callback").unwrap().0, 200, "{port}");
    }
}

#[test]
fn a_kept_port_closes_when_its_time_is_over_by_the_clock() {
    let clock = TestClock::new();
    let kept = KeptPorts::with_clock(clock.clone());
    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    kept.keep(leftover, TryEnded::SignedIn, &texts());

    clock.advance(KEPT_FOR - Duration::from_secs(1));
    kept.close_ended();
    assert_eq!(kept.count(), 1);
    assert_eq!(get(port, "/callback").unwrap().0, 200);

    clock.advance(Duration::from_secs(1));
    kept.close_ended();
    assert_eq!(kept.count(), 0);
    assert!(closes(port));
}

#[test]
fn the_thread_that_answers_closes_a_port_whose_time_is_over_by_itself() {
    let clock = TestClock::new();
    let kept = KeptPorts::with_clock(clock.clone());
    let (first, first_port, _) = cancelled_try(CallbackHost::Localhost);
    kept.keep(first, TryEnded::Ended, &texts());
    clock.advance(Duration::from_secs(5 * 60));
    let (second, second_port, _) = cancelled_try(CallbackHost::Localhost);
    kept.keep(second, TryEnded::Ended, &texts());

    clock.advance(Duration::from_secs(5 * 60));
    assert!(closes(first_port), "the first port's ten minutes are over");
    assert_eq!(get(second_port, "/callback").unwrap().0, 200);
    clock.advance(Duration::from_secs(5 * 60));
    assert!(closes(second_port));
    assert_eq!(kept.count(), 0);
}

#[test]
fn every_kept_port_closes_when_the_kept_ports_go() {
    let kept = KeptPorts::default();
    let (first, first_port, _) = cancelled_try(CallbackHost::Localhost);
    let (second, second_port, _) = cancelled_try(CallbackHost::Ip127);
    kept.keep(first, TryEnded::Replaced, &texts());
    kept.keep(second, TryEnded::SignedIn, &texts());
    assert_eq!(get(first_port, "/callback").unwrap().0, 200);
    drop(kept);
    assert!(closes(first_port));
    assert!(closes(second_port));
}

// Windows asks about the firewall for a listener on another address.
#[test]
fn a_kept_port_is_bound_to_loopback_addresses_only() {
    for host in [CallbackHost::Localhost, CallbackHost::Ip127] {
        let (leftover, port, _) = cancelled_try(host);
        let addresses = leftover.addresses();
        assert!(!addresses.is_empty());
        for address in &addresses {
            assert!(address.ip().is_loopback(), "{address}");
            assert_eq!(address.port(), port, "{address}");
        }
        if host == CallbackHost::Ip127 {
            assert_eq!(addresses, vec![v4(port)]);
        }
    }
}

#[test]
fn a_connection_that_sends_nothing_holds_up_no_other_tab() {
    let kept = KeptPorts::default();
    let (leftover, port, _) = cancelled_try(CallbackHost::Localhost);
    kept.keep(leftover, TryEnded::Replaced, &texts());
    let _idle = TcpStream::connect(v4(port)).unwrap();
    let started = Instant::now();
    assert_eq!(get(port, "/callback").unwrap().0, 200);
    assert!(started.elapsed() < Duration::from_secs(2));
}

// --- one deadline per connection, a bounded flood, the page of the moment ---

/// A client on `address` that sends one byte every 100 ms for three
/// seconds, so that no single read waits long.
fn trickle(address: SocketAddr) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let Ok(mut stream) = TcpStream::connect(address) else {
            return;
        };
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            if stream.write_all(b"G").is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    })
}

/// A connection accepted on a listener of its own, with its client.
fn trickling_connection() -> (TcpStream, thread::JoinHandle<()>) {
    let listener = TcpListener::bind(v4(0)).unwrap();
    let client = trickle(listener.local_addr().unwrap());
    let (stream, _) = listener.accept().unwrap();
    (stream, client)
}

#[test]
fn a_kept_ports_connection_that_sends_a_byte_now_and_then_ends_at_its_one_deadline() {
    let (stream, client) = trickling_connection();
    let started = Instant::now();
    answer(stream, "page", Duration::from_millis(400));
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");
    client.join().unwrap();
}

#[test]
fn a_callback_connection_that_sends_a_byte_now_and_then_ends_at_its_one_deadline() {
    let (stream, client) = trickling_connection();
    let (sender, _verdicts) = std::sync::mpsc::channel();
    let expected = super::super::Expected::new(
        "/callback",
        "state".to_string(),
        CallbackPage {
            success: "Connected.".to_string(),
            failure: "Failed.".to_string(),
        },
    );
    let started = Instant::now();
    super::super::answer(stream, &expected, &sender, Duration::from_millis(400));
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_millis(1500), "{elapsed:?}");
    client.join().unwrap();
}

#[test]
fn a_flood_of_connections_is_answered_a_few_at_a_time() {
    let kept = KeptPorts::default();
    let (leftover, port, _) = cancelled_try(CallbackHost::Ip127);
    kept.keep(leftover, TryEnded::Replaced, &texts());
    let idle: Vec<TcpStream> = (0..3 * MAX_OPEN)
        .map(|_| TcpStream::connect(v4(port)).unwrap())
        .collect();
    thread::sleep(Duration::from_millis(800));
    let open = kept.open_connections();
    assert!(open > 0 && open <= MAX_OPEN, "{open}");
    drop(idle);
    assert_eq!(get(port, "/callback").unwrap().0, 200);
}

/// The status and body of the answer on `stream`.
fn answer_on(mut stream: TcpStream) -> (u16, String) {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let status = answer
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let body = answer
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

/// A try whose tab connected while it waited and sends its callback only
/// after the try was cancelled: the connection, the try's port and state,
/// and its leftover.
fn connected_then_cancelled() -> (TcpStream, String, Leftover) {
    let pending = PendingSignIn::start(
        &Flow(CallbackHost::Ip127),
        CallbackPage {
            success: "Connected.".to_string(),
            failure: "Failed.".to_string(),
        },
    )
    .expect("listener starts");
    let url = reqwest::Url::parse(pending.auth_url()).unwrap();
    let state = url
        .query_pairs()
        .find(|(name, _)| name == "state")
        .map(|(_, value)| value.into_owned())
        .unwrap();
    let port = reqwest::Url::parse(pending.redirect_uri())
        .unwrap()
        .port()
        .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let waiting = {
        let cancel = cancel.clone();
        thread::spawn(move || pending.wait_keeping(Duration::from_secs(10), &cancel))
    };
    let early = TcpStream::connect(v4(port)).unwrap();
    // The wait accepts the connection, which says nothing yet.
    thread::sleep(Duration::from_millis(300));
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let (waited, leftover) = waiting.join().unwrap();
    assert_eq!(waited.unwrap_err(), super::super::SignInError::Cancelled);
    (early, state, leftover)
}

#[test]
fn a_tab_connected_before_its_try_ended_gets_the_page_of_how_it_ended() {
    let (mut early, state, leftover) = connected_then_cancelled();
    let kept = KeptPorts::default();
    kept.keep(leftover, TryEnded::Replaced, &texts());
    write!(
        early,
        "GET /callback?code=valid-looking&state={state} HTTP/1.1\r\nHost: x\r\n\r\n"
    )
    .unwrap();
    let (status, body) = answer_on(early);
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("Earlier try: go on in the newer tab."),
        "{body}"
    );
    assert!(!body.contains("Connected."), "{body}");
}

#[test]
fn a_tab_connected_before_its_try_ended_is_not_told_done_when_the_port_is_not_kept() {
    let (mut early, state, leftover) = connected_then_cancelled();
    drop(leftover);
    write!(
        early,
        "GET /callback?code=valid-looking&state={state} HTTP/1.1\r\nHost: x\r\n\r\n"
    )
    .unwrap();
    let (_, body) = answer_on(early);
    assert!(!body.contains("Connected."), "{body}");
}

#[test]
fn the_pages_after_the_callback_have_the_apps_language_and_direction() {
    for (params, text) in [("code=c", "Connected."), ("error=access_denied", "Failed.")] {
        let pending = PendingSignIn::start(
            &Flow(CallbackHost::Ip127),
            CallbackPage {
                success: "Connected.".to_string(),
                failure: "Failed.".to_string(),
            },
        )
        .expect("listener starts")
        .in_language("ar", true);
        let url = reqwest::Url::parse(pending.auth_url()).unwrap();
        let state = url
            .query_pairs()
            .find(|(name, _)| name == "state")
            .map(|(_, value)| value.into_owned())
            .unwrap();
        let port = reqwest::Url::parse(pending.redirect_uri())
            .unwrap()
            .port()
            .unwrap();
        let waiting = thread::spawn(move || {
            pending.wait_keeping(Duration::from_secs(10), &AtomicBool::new(false))
        });
        let (status, body) = get(port, &format!("/callback?{params}&state={state}")).unwrap();
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("<html lang=\"ar\" dir=\"rtl\">"), "{body}");
        assert!(body.contains(text), "{body}");
        let _ = waiting.join().unwrap();
    }
}

#[test]
fn a_try_replaced_before_it_finished_sends_its_tab_on_whatever_its_result() {
    for outcome in [TryEnded::SignedIn, TryEnded::Ended, TryEnded::Replaced] {
        assert_eq!(TryEnded::once_finished(true, outcome), outcome);
        assert_eq!(TryEnded::once_finished(false, outcome), TryEnded::Replaced);
    }
}

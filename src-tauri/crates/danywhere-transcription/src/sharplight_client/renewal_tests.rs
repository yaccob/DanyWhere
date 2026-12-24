//! A sign-in's token the server refuses (401) while the app still took it
//! for valid: renewed once and asked again, on every way a request with a
//! token goes (the model list, which a dictation's start asks too, a piece,
//! a recording's live words); refused again, the refusal stands as any 401
//! did before, and the sign-in stays. A page of something in between renews
//! nothing, and a key the person typed is never asked again.

use super::stub::{Answer, Request, Stub};
use super::tests::{connected, file_of, pass, until, LIMIT, LONG_LIMIT, MODELS, SOON};
use super::*;
use danywhere_core::recognition::{RunEngine, RunError, RunRequest};
use danywhere_core::speech_engine::{SpeechEngine, StreamRequest, StreamUpdate};
use danywhere_core::speech_server::ServerLink;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const REFUSED: &str = r#"{"error":{"message":"invalid token","code":"invalid_api_key"}}"#;
const TEXT: &str = r#"{"text":"Hallo","language":"de"}"#;
const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
const PIECES: &str = "/v1/audio/transcriptions";

/// A sign-in that holds one token, `slt_1` first, until a refusal renews
/// it, as the app's sign-in does: a refusal of a token that is no longer
/// the one held gives the one held.
struct Renewing {
    held: Mutex<Option<String>>,
    issued: AtomicUsize,
    /// How often a refusal asked for a renewal.
    renewals: AtomicUsize,
    /// Why a renewal gives no token, where it gives none.
    renewal_fails: Mutex<Option<BearerFault>>,
    /// The sign-in the token came from is no longer in use: a renewal
    /// gives the refused token back.
    another_sign_in: std::sync::atomic::AtomicBool,
}

impl Renewing {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            held: Mutex::new(Some("slt_1".to_string())),
            issued: AtomicUsize::new(1),
            renewals: AtomicUsize::new(0),
            renewal_fails: Mutex::new(None),
            another_sign_in: std::sync::atomic::AtomicBool::new(false),
        })
    }

    fn renewals(&self) -> usize {
        self.renewals.load(Ordering::SeqCst)
    }

    /// The token the sign-in holds now: `None` once it has ended.
    fn held(&self) -> Option<String> {
        self.held.lock().unwrap().clone()
    }

    fn renewal_fails(&self, fault: BearerFault) {
        *self.renewal_fails.lock().unwrap() = Some(fault);
    }
}

impl BearerSource for Renewing {
    fn identity(&self) -> String {
        "google:sub-renewing".to_string()
    }

    fn bearer(&self) -> BearerFuture<'_> {
        let held = self.held.lock().unwrap().clone();
        Box::pin(async move { held.ok_or(BearerFault::Expired) })
    }

    fn renew_refused(&self, token: &str) -> BearerFuture<'_> {
        self.renewals.fetch_add(1, Ordering::SeqCst);
        if self.another_sign_in.load(Ordering::SeqCst) {
            let token = token.to_string();
            return Box::pin(async move { Ok(token) });
        }
        let answer = match *self.renewal_fails.lock().unwrap() {
            Some(fault) => Err(fault),
            None => {
                let mut held = self.held.lock().unwrap();
                if held.as_deref() == Some(token) {
                    let issued = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
                    *held = Some(format!("slt_{issued}"));
                }
                held.clone().ok_or(BearerFault::Expired)
            }
        };
        Box::pin(async move { answer })
    }
}

/// Every request to `path` with one of the tokens `refused` is refused with
/// 401; every other one gets `taken`.
fn refusing(stub: &Stub, path: &str, refused: &[&str], taken: Answer) {
    let refused: Vec<String> = refused
        .iter()
        .map(|token| format!("Bearer {token}"))
        .collect();
    stub.handle(
        path,
        Arc::new(move |request: &Request| {
            let bearer = request.headers.get("authorization").cloned();
            if bearer.is_some_and(|bearer| refused.contains(&bearer)) {
                Answer::json(401, REFUSED)
            } else {
                taken.clone()
            }
        }),
    );
}

/// The tokens the requests to `path` carried, in order.
fn tokens_at(stub: &Stub, path: &str) -> Vec<String> {
    stub.seen_at(path)
        .iter()
        .map(|request| {
            request
                .headers
                .get("authorization")
                .map(|bearer| bearer.trim_start_matches("Bearer ").to_string())
                .unwrap_or_default()
        })
        .collect()
}

/// A link in the app's rhythm on a clock the test moves: it asks by itself
/// only where the app's link would, never in a fixed rhythm, and only once
/// the test moves its clock.
fn link_to(stub: &Stub, source: &Arc<Renewing>) -> SharplightClient {
    let client = moved_link();
    client.set_target(SharplightTarget::signed_in(
        &stub.base(),
        Arc::clone(source) as Arc<dyn BearerSource>,
    ));
    client
}

fn fault_of(client: &SharplightClient) -> Option<BearerFault> {
    client.0.status.borrow().fault
}

fn asked_once(client: &SharplightClient) -> bool {
    client.0.status.borrow().asked_at.is_some()
}

/// A link in the app's rhythm on a clock the test moves, set to nothing.
fn moved_link() -> SharplightClient {
    SharplightClient::start_moved(Rhythm::APP, None).0
}

/// Nothing more reaches `path` in five hours of `client`'s clock: no loop,
/// nothing asked in the background.
fn stays_at(client: &SharplightClient, stub: &Stub, path: &str, count: usize) {
    pass(client, &client.clock(), Duration::from_secs(5 * 60 * 60));
    assert_eq!(
        stub.seen_at(path).len(),
        count,
        "{:?}",
        tokens_at(stub, path)
    );
}

// --- The model list, and with it a dictation's start ----------------------

#[test]
fn a_refused_token_is_renewed_once_and_the_model_list_asked_again() {
    let stub = Stub::start();
    refusing(&stub, "/v1/models", &["slt_1"], Answer::json(200, MODELS));
    let source = Renewing::new();
    let client = link_to(&stub, &source);
    until("connected", || connected(&client));
    assert_eq!(tokens_at(&stub, "/v1/models"), ["slt_1", "slt_2"]);
    assert_eq!(source.renewals(), 1);
    assert_eq!(source.held(), Some("slt_2".to_string()));
    assert_eq!(fault_of(&client), None);

    // A dictation's start asks with the renewed token, which is taken.
    pass(
        &client,
        &client.clock(),
        FRESH_FOR_USE + Duration::from_secs(1),
    );
    client.before_use();
    until("asked for the dictation", || {
        stub.seen_at("/v1/models").len() == 3
    });
    assert_eq!(tokens_at(&stub, "/v1/models")[2], "slt_2");
    assert_eq!(source.renewals(), 1);
}

#[test]
fn a_renewed_token_refused_again_stands_as_a_401_did_and_keeps_the_sign_in() {
    let stub = Stub::start();
    refusing(
        &stub,
        "/v1/models",
        &["slt_1", "slt_2"],
        Answer::json(200, MODELS),
    );
    let source = Renewing::new();
    let client = link_to(&stub, &source);
    until("asked", || asked_once(&client));
    assert_eq!(tokens_at(&stub, "/v1/models"), ["slt_1", "slt_2"]);
    assert_eq!(source.renewals(), 1);
    // What a 401 always said: the server refuses the app; the sign-in
    // stays, with the renewed token, and nothing ends it.
    assert_eq!(
        client.state(),
        LinkState::Down(Down::Refused(Refused::Unauthorized))
    );
    assert_eq!(fault_of(&client), None);
    assert_eq!(source.held(), Some("slt_2".to_string()));
    // No loop, nothing asked in the background.
    stays_at(&client, &stub, "/v1/models", 2);
}

#[test]
fn a_renewal_that_fails_says_why_and_not_that_the_server_refuses() {
    for (fault, down) in [
        (BearerFault::Unreachable, Down::Unreachable),
        (BearerFault::Busy, Down::Busy),
    ] {
        let stub = Stub::start();
        refusing(&stub, "/v1/models", &["slt_1"], Answer::json(200, MODELS));
        let source = Renewing::new();
        source.renewal_fails(fault);
        // A server not reached or busy is asked again in the retry rhythm,
        // once the test moves the link's clock: the first ask alone is
        // looked at.
        let client = link_to(&stub, &source);
        until("asked", || asked_once(&client));
        assert_eq!(client.state(), LinkState::Down(down), "{fault:?}");
        assert_eq!(fault_of(&client), Some(fault));
        assert_eq!(source.renewals(), 1, "{fault:?}");
        assert_eq!(source.held(), Some("slt_1".to_string()), "{fault:?}");
        assert_eq!(tokens_at(&stub, "/v1/models"), ["slt_1"], "{fault:?}");
    }
}

#[test]
fn a_key_the_person_typed_is_never_asked_again_after_a_refusal() {
    let stub = Stub::start();
    refusing(
        &stub,
        "/v1/models",
        &["sl_typed_key"],
        Answer::json(200, MODELS),
    );
    let client = moved_link();
    client.set_target(SharplightTarget::from_settings(
        &stub.base(),
        "sl_typed_key",
    ));
    until("asked", || asked_once(&client));
    assert_eq!(
        client.state(),
        LinkState::Down(Down::Refused(Refused::Unauthorized))
    );
    assert_eq!(fault_of(&client), None);
    stays_at(&client, &stub, "/v1/models", 1);
}

#[test]
fn a_403_is_no_reason_to_renew() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            403,
            r#"{"error":{"message":"no","code":"forbidden"}}"#,
        )],
    );
    let source = Renewing::new();
    let client = link_to(&stub, &source);
    until("asked", || asked_once(&client));
    assert_eq!(source.renewals(), 0);
    assert_eq!(
        client.state(),
        LinkState::Down(Down::Refused(Refused::Unauthorized))
    );
    stays_at(&client, &stub, "/v1/models", 1);
}

#[test]
fn a_401_page_of_something_in_between_renews_nothing_for_the_model_list() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::html(401)]);
    let source = Renewing::new();
    let client = link_to(&stub, &source);
    until("asked", || asked_once(&client));
    assert_eq!(client.state(), LinkState::Down(Down::Unreachable));
    assert_eq!(source.renewals(), 0);
    // A server not reached is asked again in the link's rhythm, at 5, 15,
    // 35, 75, 155 and 315 s, but never with another token.
    pass(&client, &client.clock(), Duration::from_secs(10 * 60));
    let tokens = tokens_at(&stub, "/v1/models");
    assert_eq!(tokens, ["slt_1"; 7]);
}

/// The sign-in the refused token came from is no longer the one in use
/// (signed in elsewhere or as somebody else): the renewal gives nothing
/// new, the refusal stands, and no other token goes to this server.
#[test]
fn a_refusal_after_the_sign_in_changed_stands_without_another_token() {
    let stub = Stub::start();
    refusing(&stub, "/v1/models", &["slt_1"], Answer::json(200, MODELS));
    let source = Renewing::new();
    source.another_sign_in.store(true, Ordering::SeqCst);
    let client = link_to(&stub, &source);
    until("asked", || asked_once(&client));
    assert_eq!(
        client.state(),
        LinkState::Down(Down::Refused(Refused::Unauthorized))
    );
    assert_eq!(source.renewals(), 1);
    stays_at(&client, &stub, "/v1/models", 1);
}

// --- A piece of a dictation ------------------------------------------------

/// A link connected to `stub` with `source`, whose model list takes every
/// token, and the engine of its pieces with Parakeet Ultra loaded.
fn pieces_of(stub: &Stub, source: &Arc<Renewing>) -> (SharplightClient, SharplightRuns) {
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = link_to(stub, source);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    (client, runs)
}

#[test]
fn a_piece_refused_for_its_token_goes_once_more_with_the_renewed_one() {
    let stub = Stub::start();
    refusing(&stub, PIECES, &["slt_1"], Answer::json(200, TEXT));
    let source = Renewing::new();
    let (_client, runs) = pieces_of(&stub, &source);
    let text = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert_eq!(text.map(|text| text.text), Ok("Hallo".to_string()));
    assert_eq!(tokens_at(&stub, PIECES), ["slt_1", "slt_2"]);
    assert_eq!(source.renewals(), 1);
    assert_eq!(source.held(), Some("slt_2".to_string()));
}

#[test]
fn a_piece_refused_again_after_the_renewal_keeps_the_audio_and_the_sign_in() {
    let stub = Stub::start();
    refusing(&stub, PIECES, &["slt_1", "slt_2"], Answer::json(200, TEXT));
    let source = Renewing::new();
    let (client, runs) = pieces_of(&stub, &source);
    let request = RunRequest {
        only_there: true,
        ..RunRequest::default()
    };
    let started = Instant::now();
    let outcome = runs.run(&[0.0; 160], &request, LONG_LIMIT);
    // No text: the recording waits in History, as for any piece the server
    // refuses; the run doesn't wait for its limit.
    assert!(outcome.is_err(), "{outcome:?}");
    assert!(started.elapsed() < SOON, "{:?}", started.elapsed());
    assert_eq!(tokens_at(&stub, PIECES), ["slt_1", "slt_2"]);
    assert_eq!(source.renewals(), 1);
    // The refusal stands as a 401 did: the piece's reason is the server's
    // refusal, and the sign-in stays.
    assert_eq!(client.refused_piece(), Some(ServerDown::Unauthorized));
    assert_eq!(fault_of(&client), None);
    assert!(source.held().is_some());
    stays_at(&client, &stub, PIECES, 2);
}

#[test]
fn a_piece_whose_renewal_fails_offline_goes_to_this_computer() {
    let stub = Stub::start();
    refusing(&stub, PIECES, &["slt_1"], Answer::json(200, TEXT));
    let source = Renewing::new();
    let (_client, runs) = pieces_of(&stub, &source);
    source.renewal_fails(BearerFault::Unreachable);
    match runs.run(&[0.0; 160], &RunRequest::default(), LIMIT) {
        Err(RunError::Unreachable { .. }) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(tokens_at(&stub, PIECES), ["slt_1"]);
    assert_eq!(source.renewals(), 1);
    assert_eq!(source.held(), Some("slt_1".to_string()));
}

#[test]
fn a_piece_answered_by_a_401_page_of_something_in_between_renews_nothing() {
    let stub = Stub::start();
    stub.answer(PIECES, vec![Answer::html(401)]);
    let source = Renewing::new();
    let (client, runs) = pieces_of(&stub, &source);
    let outcome = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(outcome.is_err(), "{outcome:?}");
    assert_eq!(tokens_at(&stub, PIECES), ["slt_1"]);
    assert_eq!(source.renewals(), 0);
    assert_eq!(client.refused_piece(), Some(ServerDown::Unreachable));
}

#[test]
fn a_piece_with_a_typed_key_is_refused_once_as_today() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    refusing(&stub, PIECES, &["sl_typed_key"], Answer::json(200, TEXT));
    let client = moved_link();
    client.set_target(SharplightTarget::from_settings(
        &stub.base(),
        "sl_typed_key",
    ));
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    match runs.run(&[0.0; 160], &RunRequest::default(), LIMIT) {
        Err(RunError::Failed(reason)) => assert!(reason.contains("401"), "{reason}"),
        other => panic!("{other:?}"),
    }
    stays_at(&client, &stub, PIECES, 1);
}

// --- A recording's live words ---------------------------------------------

fn german() -> StreamRequest {
    StreamRequest {
        language: Some("de".to_string()),
    }
}

#[test]
fn a_live_stream_refused_for_its_token_opens_with_the_renewed_one() {
    let stub = Stub::start();
    refusing(
        &stub,
        PIECES,
        &["slt_1"],
        Answer::live(&[
            (
                0,
                r#"{"type":"session.created","session":{"language":"de"}}"#,
            ),
            (
                0,
                r#"{"type":"transcript.final","text":"Hallo","words":[],"received":1}"#,
            ),
        ]),
    );
    let source = Renewing::new();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = link_to(&stub, &source);
    until("connected", || connected(&client));
    let got = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let got = Arc::clone(&got);
        Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
    };
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream");
    stream.feed(&[0.1; 320]);
    until("the words", || !got.lock().unwrap().is_empty());
    assert_eq!(
        got.lock().unwrap().clone(),
        [StreamUpdate::Final("Hallo".to_string())]
    );
    assert_eq!(tokens_at(&stub, PIECES), ["slt_1", "slt_2"]);
    assert_eq!(source.renewals(), 1);
}

/// A stream of the preview's model on `client`, whose words go to `got`.
fn stream_on(
    client: &SharplightClient,
    got: &Arc<Mutex<Vec<StreamUpdate>>>,
) -> Box<dyn danywhere_core::speech_engine::SpeechStream> {
    let sink = {
        let got = Arc::clone(got);
        Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
    };
    client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream")
}

#[test]
fn a_live_stream_refused_again_shows_no_words_and_keeps_the_sign_in() {
    let stub = Stub::start();
    refusing(
        &stub,
        PIECES,
        &["slt_1", "slt_2"],
        Answer::live(&[(
            0,
            r#"{"type":"transcript.final","text":"Hallo","words":[],"received":1}"#,
        )]),
    );
    let source = Renewing::new();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = link_to(&stub, &source);
    until("connected", || connected(&client));
    let got = Arc::new(Mutex::new(Vec::new()));
    let mut stream = stream_on(&client, &got);
    stream.feed(&[0.1; 320]);
    until("refused twice", || stub.seen_at(PIECES).len() == 2);
    stays_at(&client, &stub, PIECES, 2);
    assert!(got.lock().unwrap().is_empty());
    assert_eq!(source.renewals(), 1);
    assert_eq!(source.held(), Some("slt_2".to_string()));
}

#[test]
fn a_live_handshake_answered_by_a_page_in_between_renews_nothing() {
    let stub = Stub::start();
    stub.answer(PIECES, vec![Answer::html(401)]);
    let source = Renewing::new();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = link_to(&stub, &source);
    until("connected", || connected(&client));
    let got = Arc::new(Mutex::new(Vec::new()));
    let mut stream = stream_on(&client, &got);
    stream.feed(&[0.1; 320]);
    until("the handshake", || stub.seen_at(PIECES).len() == 1);
    stays_at(&client, &stub, PIECES, 1);
    assert!(got.lock().unwrap().is_empty());
    assert_eq!(source.renewals(), 0);
    assert_eq!(source.held(), Some("slt_1".to_string()));
}

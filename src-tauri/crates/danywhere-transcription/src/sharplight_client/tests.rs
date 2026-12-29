use super::clock::LinkClock;
use super::stub::{Answer, Stub};
use super::*;
use crate::server_client::{Hello, ServerStatus};
use danywhere_core::recognition::{LoadRequest, RunEngine, RunError, RunRequest};
use danywhere_core::server_protocol::Limits;
use danywhere_core::speech_server::{ServerDown, ServerLink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(super) const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model","sharplight":{"kind":"task"}},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"},
    {"id":"gemma-4-12b","object":"model","sharplight":{"kind":"chat"}}]}"#;

pub(super) const KEY: &str = "sl_test_key";

/// A client polling every 50 ms, set to `stub` with the test key.
fn client_at(stub: &Stub) -> SharplightClient {
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    client
}

/// How long a test waits for what is sure to come: a busy machine that
/// wakes its threads late may take long, and only a failure waits for all
/// of it.
pub(super) const COMES_WITHIN: Duration = Duration::from_secs(30);

/// Waits until `told` holds, [`COMES_WITHIN`] at most.
pub(super) fn until(what: &str, told: impl Fn() -> bool) {
    until_within(what, COMES_WITHIN, told);
}

/// Waits until the link on a clock the test moves waits for nothing but
/// that clock, its target and wishes, with all that was handed to it taken
/// in and told to whoever follows it on its runtime; gives the next moment
/// it waits for on that clock.
pub(super) fn settled(client: &SharplightClient) -> Option<Instant> {
    let end = Instant::now() + COMES_WITHIN;
    loop {
        // Yielding, not sleeping: a sleep may wake long after the link
        // rests, and a test passes many such moments.
        let Some(rest) = client.resting() else {
            assert!(Instant::now() < end, "the link never waits for its clock");
            std::thread::yield_now();
            continue;
        };
        client.others_had_their_turn();
        if client.resting().as_ref() == Some(&rest) {
            return rest.next;
        }
    }
}

/// Lets `long` pass on the link's clock, moment by moment that the link
/// waits for, each taken in before the clock moves on.
pub(super) fn pass(client: &SharplightClient, clock: &LinkClock, long: Duration) {
    let end = clock.now() + long;
    loop {
        match settled(client) {
            Some(next) if next <= end => clock.move_to(next),
            _ => {
                clock.move_to(end);
                settled(client);
                return;
            }
        }
    }
}

/// Lets the link's clock pass, moment by moment that the link waits for,
/// until `told` holds once the link took in the last one, `long` at most;
/// gives how long that took on the link's clock.
pub(super) fn pass_until(
    client: &SharplightClient,
    clock: &LinkClock,
    what: &str,
    long: Duration,
    told: impl Fn() -> bool,
) -> Duration {
    let start = clock.now();
    let end = start + long;
    loop {
        let next = settled(client);
        if told() {
            return clock.since(start);
        }
        match next {
            Some(next) if next <= end => clock.move_to(next),
            _ => panic!("never within {long:?} of the link's time: {what}"),
        }
    }
}

/// How long a test waits for what follows a port nobody listens on: Windows
/// refuses a connection to it only after about two seconds, Linux and macOS
/// at once.
pub(super) const REFUSED_WITHIN: Duration = Duration::from_secs(10);

/// Waits until `told` holds, `within` at most.
pub(super) fn until_within(what: &str, within: Duration, told: impl Fn() -> bool) {
    let end = Instant::now() + within;
    while !told() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn connected(client: &SharplightClient) -> bool {
    matches!(client.state(), LinkState::Connected(_))
}

fn file(name: &str) -> LoadRequest {
    LoadRequest {
        model: PathBuf::from(format!("/models/{name}")),
        cpu_only: false,
        live: false,
    }
}

/// The file the catalog's model `catalog_id` is downloaded as.
pub(super) fn file_of(catalog_id: &str) -> LoadRequest {
    let app_id = danywhere_core::catalog::app_model_id(catalog_id).unwrap();
    let name = std::path::Path::new(app_id)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap()
        .to_string();
    assert_eq!(
        danywhere_core::catalog::catalog_id_of_file(&name),
        Some(catalog_id),
        "{name}"
    );
    file(&name)
}

pub(super) const LIMIT: Duration = Duration::from_secs(3);

/// A run's limit where something else is to end the run long before it.
pub(super) const LONG_LIMIT: Duration = Duration::from_secs(60);

/// Within this whatever doesn't wait for [`LONG_LIMIT`] ends, however busy
/// the machine.
pub(super) const SOON: Duration = Duration::from_secs(30);

/// When a stub's answer comes that a run's limit or a cancel is to beat.
const TOO_LATE: Duration = Duration::from_secs(20);

#[test]
fn a_target_is_a_checked_address_and_its_key() {
    assert!(SharplightTarget::from_settings("https://api.danywhere.net/v1", "k").is_some());
    assert!(SharplightTarget::from_settings("wss://server.example:8443", "k").is_none());
    assert!(SharplightTarget::from_settings("", "k").is_none());
}

#[test]
fn the_server_offers_what_its_model_list_names_through_the_apps_table() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = client_at(&stub);
    assert!(client.wanted());
    until("connected", || connected(&client));

    let mut offer = client.offer().unwrap();
    offer.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(offer.len(), 2, "{offer:?}");
    assert_eq!(offer[0].id, "nemotron-3.5-asr-streaming-0.6b");
    assert!(offer[0].live && !offer[0].whole);
    assert_eq!(offer[1].id, "parakeet-ultra");
    assert!(offer[1].whole && !offer[1].live);
    assert_eq!(client.name(), Some("127.0.0.1".to_string()));

    let state = client.settings_state();
    assert_eq!(state.status, ServerStatus::Connected);
    assert_eq!(state.text_models, vec!["parakeet-ultra".to_string()]);

    let asked = stub.seen_at("/v1/models");
    assert!(!asked.is_empty());
    assert_eq!(asked[0].method, "GET");
    assert_eq!(
        asked[0].headers.get("authorization").map(String::as_str),
        Some("Bearer sl_test_key")
    );
}

/// Sharplight lists every installation in every room's model list under a
/// catalog name too (`catalog.whisper-large-v3-turbo.Q8_0`); the page Server
/// and the onboarding read the text models from here, and only the app's
/// table's names count (sidecar qa/2026-12-11_1340).
#[test]
fn a_model_listed_under_a_catalog_name_writes_no_text() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[
                {"id":"catalog.whisper-large-v3-turbo.Q8_0","object":"model"},
                {"id":"parakeet-ultra","object":"model"},
                {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"}]}"#,
        )],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let state = client.settings_state();
    assert_eq!(state.text_models, vec!["parakeet-ultra".to_string()]);
    assert_eq!(
        state.live_models,
        vec!["nemotron-3.5-asr-streaming-0.6b".to_string()]
    );
}

#[test]
fn a_refused_key_an_unreachable_server_and_something_else_each_say_so() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            401,
            r#"{"error":{"message":"bad key","code":"invalid_api_key"}}"#,
        )],
    );
    let client = client_at(&stub);
    until("refused", || {
        client.settings_state().status == ServerStatus::UnknownKey
    });
    assert_eq!(client.offer(), None);
    assert!(client.wanted());

    let other = Stub::start();
    other.answer("/v1/models", vec![Answer::json(200, "<html>a page</html>")]);
    client.set_target(SharplightTarget::from_settings(&other.base(), KEY));
    until("no server", || {
        client.settings_state().status == ServerStatus::NotAServer
    });

    // Nothing listens on that port.
    let base = format!("{}/v1", danywhere_core::test_ports::refused_url());
    client.set_target(SharplightTarget::from_settings(&base, KEY));
    until_within("unreachable", REFUSED_WITHIN, || {
        client.settings_state().status == ServerStatus::Unreachable
    });
    until_within("failing", REFUSED_WITHIN, || client.failing());

    // The poll that asks the port nobody listens on ends first.
    client.set_target(None);
    until_within("off", REFUSED_WITHIN, || {
        client.settings_state().status == ServerStatus::Off
    });
    assert!(!client.wanted());
    assert!(!client.failing());
}

#[test]
fn a_busy_server_says_so_and_a_front_that_lost_it_doesnt_answer() {
    // A full server, or its front's limit: 429 with a time to come back.
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            429,
            r#"{"error":{"message":"busy","type":"rate_limit_error","code":"model_busy"}}"#,
        )
        .with_header("Retry-After", "1")],
    );
    let client = client_at(&stub);
    until("busy", || {
        client.settings_state().status == ServerStatus::Busy
    });
    assert_eq!(client.offer(), None);

    // A server that can't take more now: 503, busy as well.
    let full = Stub::start();
    full.answer("/v1/models", vec![Answer::json(503, "{}"); 4]);
    client.set_target(SharplightTarget::from_settings(&full.base(), KEY));
    until("503: busy", || {
        client.settings_state().status == ServerStatus::Busy
    });

    // The front answers for a server behind it that is gone.
    for status in [502, 504] {
        let front = Stub::start();
        front.answer(
            "/v1/models",
            vec![Answer::json(status, r#"{"error":"upstream"}"#)],
        );
        client.set_target(SharplightTarget::from_settings(&front.base(), KEY));
        // An ask of the front before, which is gone, may still run.
        until_within(&format!("{status}: unreachable"), REFUSED_WITHIN, || {
            client.settings_state().status == ServerStatus::Unreachable
        });
    }

    // Once the server answers, it is there again.
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until_within("there again", REFUSED_WITHIN, || connected(&client));
}

#[test]
fn whoever_asked_is_told_each_time_the_links_state_changes() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let every = Duration::from_secs(60);
    let (client, clock) = SharplightClient::start_moved(Rhythm::every(every), None);
    let changes = Arc::new(Mutex::new(0_usize));
    {
        let changes = Arc::clone(&changes);
        client.when_state_changes(move || {
            *changes.lock().unwrap_or_else(PoisonError::into_inner) += 1
        });
    }
    let count = || *changes.lock().unwrap_or_else(PoisonError::into_inner);
    // The followers run on the core's runtime, beside the link's clock:
    // what a change would have told them they hear within a moment of the
    // computer's time.
    let followers_had_their_moment = || std::thread::sleep(Duration::from_millis(200));
    pass(&client, &clock, 10 * every);
    followers_had_their_moment();
    assert_eq!(count(), 0, "no server is set, and nothing changed");

    // A server is set (connecting), and it answers (connected).
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || connected(&client));
    until("told of the server", || count() >= 1);
    settled(&client);
    followers_had_their_moment();
    // Polls that answer as before change no state.
    let (there, asked) = (count(), models_asked(&stub));
    pass(&client, &clock, 10 * every);
    assert_eq!(models_asked(&stub), asked + 10, "polled every minute");
    followers_had_their_moment();
    assert_eq!(count(), there, "a server that answers alike tells nothing");

    // It stops knowing the key.
    stub.answer(
        "/v1/models",
        vec![Answer::json(401, r#"{"error":{"code":"invalid_api_key"}}"#)],
    );
    pass(&client, &clock, every);
    until("told of the refusal", || count() > there);
    let refused = count();

    // The server is taken away.
    client.set_target(None);
    until("told of none", || count() > refused);
}

#[test]
fn a_model_loads_only_where_the_server_offers_it_for_pieces() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();

    let loaded = runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    assert_eq!(loaded.provider, "server");
    assert_eq!(loaded.device, "127.0.0.1");
    assert!(!loaded.takes_vocabulary && !loaded.translates);

    // The server doesn't list Whisper; the preview's model writes no text;
    // a file of the user's is no model the app asks for.
    assert!(runs
        .load(&file_of("whisper-large-v3-turbo"), LIMIT)
        .is_err());
    assert!(runs
        .load(&file_of("nemotron-3.5-asr-streaming-0.6b"), LIMIT)
        .is_err());
    assert!(runs.load(&file("my-own-model.gguf"), LIMIT).is_err());
}

#[test]
fn a_piece_goes_out_as_a_wav_with_its_model_and_language_and_its_text_comes_back() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(
            200,
            r#"{"text":" Das ist ein Test.","language":"de","duration":1.0,"segments":[]}"#,
        )],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    let pcm: Vec<f32> = (0..1600).map(|n| (n as f32 / 1600.0) - 0.5).collect();
    let request = RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    };
    let text = runs.run(&pcm, &request, LIMIT).unwrap();
    assert_eq!(text.text, " Das ist ein Test.");
    assert_eq!(text.language.as_deref(), Some("de"));

    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent.len(), 1);
    let sent = &sent[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(
        sent.headers.get("authorization").map(String::as_str),
        Some("Bearer sl_test_key")
    );
    assert!(sent
        .headers
        .get("content-type")
        .is_some_and(|value| value.starts_with("multipart/form-data; boundary=")));
    assert_eq!(sent.field("model").as_deref(), Some("parakeet-ultra"));
    assert_eq!(sent.field("language").as_deref(), Some("de"));
    assert_eq!(
        sent.field("response_format").as_deref(),
        Some("verbose_json")
    );
    assert_eq!(sent.field("prompt"), None);

    let wav = sent.file().unwrap();
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "mono");
    assert_eq!(
        u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
        16_000
    );
    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "pcm16");
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(wav.len(), 44 + 1600 * 2);
}

/// A link to a server that runs pieces with `answers`, with Parakeet Ultra
/// loaded.
fn runs_at(stub: &Stub, answers: Vec<Answer>) -> (SharplightClient, SharplightRuns) {
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer("/v1/audio/transcriptions", answers);
    let client = client_at(stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    (client, runs)
}

/// The piece being spoken is one request from its first sample on: the
/// server has its audio while the person still speaks, and the form it ends
/// as holds the same samples, model and language as a piece sent whole.
#[test]
fn a_piece_goes_out_while_it_is_spoken_and_ends_as_the_same_form() {
    let stub = Stub::start();
    let (_client, runs) = runs_at(
        &stub,
        vec![Answer::json(
            200,
            r#"{"text":" Das ist ein Test.","language":"de"}"#,
        )],
    );
    let pcm: Vec<f32> = (0..32_000).map(|n| (n as f32 / 32_000.0) - 0.5).collect();
    let request = RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    };
    runs.run(&pcm, &request, LIMIT).unwrap();

    let mut ahead = runs.begin_run(480_000).expect("audio while it is spoken");
    ahead.feed(&pcm[..16_000]);
    until("the first second is there", || stub.arrived() >= 32_000);
    ahead.feed(&pcm[16_000..]);
    until("the second one is there", || stub.arrived() >= 64_000);
    assert_eq!(
        stub.seen_at("/v1/audio/transcriptions").len(),
        1,
        "the request isn't whole before the recording ends"
    );
    let text = ahead.finish(&request, LIMIT).unwrap();
    assert_eq!(text.text, " Das ist ein Test.");
    assert_eq!(text.language.as_deref(), Some("de"));

    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent.len(), 2);
    let (whole, spoken) = (&sent[0], &sent[1]);
    assert_eq!(
        spoken.headers.get("authorization"),
        whole.headers.get("authorization")
    );
    for field in ["model", "language", "response_format", "prompt"] {
        assert_eq!(spoken.field(field), whole.field(field), "{field}");
    }
    let (whole, spoken) = (whole.file().unwrap(), spoken.file().unwrap());
    assert_eq!(spoken.len(), whole.len());
    assert_eq!(spoken[44..], whole[44..], "the same samples");
    // Only the two lengths in the WAV's head differ: the piece's isn't known
    // when it begins, so they name the longest it can get, and whoever reads
    // the file takes what is there.
    assert_eq!(spoken[..4], whole[..4]);
    assert_eq!(spoken[8..40], whole[8..40]);
    let stated = u32::from_le_bytes([spoken[40], spoken[41], spoken[42], spoken[43]]);
    assert_eq!(stated, 960_000);
}

/// A piece that is cut or cancelled while it is spoken never becomes a
/// request the server could run.
#[test]
fn a_piece_dropped_while_it_is_spoken_is_no_request() {
    let stub = Stub::start();
    let (_client, runs) = runs_at(&stub, vec![Answer::json(200, r#"{"text":"nie"}"#)]);
    let mut ahead = runs.begin_run(480_000).expect("audio while it is spoken");
    ahead.feed(&[0.0; 16_000]);
    until("its audio is on its way", || stub.arrived() >= 32_000);
    drop(ahead);
    // The next one is, and the server saw nothing else.
    let mut ahead = runs.begin_run(480_000).unwrap();
    ahead.feed(&[0.0; 160]);
    ahead.finish(&RunRequest::default(), LIMIT).unwrap();
    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].file().unwrap().len(), 44 + 320);
}

/// Every way it can end without a text is one the caller sends the piece
/// whole after.
#[test]
fn a_piece_sent_while_spoken_says_why_it_gave_no_text() {
    let stub = Stub::start();
    let (client, runs) = runs_at(
        &stub,
        vec![
            Answer::json(
                429,
                r#"{"error":{"message":"busy","code":"rate_limit_exceeded"}}"#,
            ),
            Answer::json(200, r#"{"text":"zu spät"}"#).after(TOO_LATE),
        ],
    );
    let begun = |runs: &SharplightRuns| {
        let mut ahead = runs.begin_run(480_000).expect("audio while it is spoken");
        ahead.feed(&[0.0; 160]);
        ahead
    };
    // Busy: not asked again here, the whole piece is what asks again.
    let answer = begun(&runs).finish(&RunRequest::default(), LIMIT);
    assert!(
        matches!(&answer, Err(RunError::Failed(reason)) if reason.contains("429")),
        "{answer:?}"
    );
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 1);

    // Without the limit its text would come.
    let answer = begun(&runs).finish(&RunRequest::default(), Duration::from_millis(300));
    assert!(
        matches!(answer, Err(RunError::Unreachable { sent: true, .. })),
        "{answer:?}"
    );

    let seen = stub.seen_at("/v1/audio/transcriptions").len();
    let ahead = begun(&runs);
    let cancelled = std::thread::spawn(move || ahead.finish(&RunRequest::default(), LONG_LIMIT));
    until("the piece is at the server", || {
        stub.seen_at("/v1/audio/transcriptions").len() > seen
    });
    runs.cancel();
    assert_eq!(cancelled.join().unwrap(), Err(RunError::Cancelled));

    // A server that is gone.
    let base = format!("{}/v1", danywhere_core::test_ports::refused_url());
    client.set_target(SharplightTarget::from_settings(&base, KEY));
    let answer = begun(&runs).finish(&RunRequest::default(), REFUSED_WITHIN);
    assert!(
        matches!(answer, Err(RunError::Unreachable { .. })),
        "{answer:?}"
    );
}

/// The line goes while the person speaks: what they say after it is taken as
/// before, the end says at once that nothing came of it instead of waiting
/// its limit, and the same audio sent whole gets its text.
#[test]
fn a_connection_that_breaks_while_spoken_is_known_at_the_end_and_the_whole_piece_still_goes() {
    let stub = Stub::start();
    let (_client, runs) = runs_at(&stub, vec![Answer::json(200, r#"{"text":"ganz"}"#)]);
    stub.hang_up_after(32_000);
    let mut ahead = runs.begin_run(480_000).expect("audio while it is spoken");
    ahead.feed(&[0.0; 16_000]);
    until("the line went after a second", || stub.arrived() >= 32_000);
    for _ in 0..10 {
        ahead.feed(&[0.0; 1_600]);
        std::thread::sleep(Duration::from_millis(10));
    }
    let started = Instant::now();
    let answer = ahead.finish(&RunRequest::default(), LONG_LIMIT);
    assert!(
        matches!(answer, Err(RunError::Unreachable { sent: true, .. })),
        "{answer:?}"
    );
    assert!(started.elapsed() < SOON);
    assert!(stub.seen_at("/v1/audio/transcriptions").is_empty());

    let text = runs.run(&[0.0; 32_000], &RunRequest::default(), LIMIT);
    assert_eq!(text.unwrap().text, "ganz");
    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].file().unwrap().len(), 44 + 64_000);
}

/// Without a model or a server there is nothing to send a piece to, and a
/// translation goes to an endpoint that is known only at the end.
#[test]
fn a_piece_goes_out_while_spoken_only_with_a_model_and_a_server() {
    let stub = Stub::start();
    let (client, runs) = runs_at(&stub, vec![Answer::json(200, r#"{"text":"da"}"#)]);
    let ahead = runs.begin_run(480_000).expect("audio while it is spoken");
    let translate = RunRequest {
        translate: true,
        ..Default::default()
    };
    assert!(matches!(
        ahead.finish(&translate, LIMIT),
        Err(RunError::Failed(_))
    ));
    client.set_target(None);
    assert!(runs.begin_run(480_000).is_none(), "no server");
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    runs.unload();
    assert!(runs.begin_run(480_000).is_none(), "no model");
}

#[test]
fn whisper_gets_the_word_lists_as_its_prompt_and_a_translation_goes_to_its_endpoint() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"whisper-large-v3-turbo"}]}"#,
        )],
    );
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"Hallo Sharplight"}"#)],
    );
    stub.answer(
        "/v1/audio/translations",
        vec![Answer::json(200, r#"{"text":"Hello Sharplight"}"#)],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    let loaded = runs
        .load(&file_of("whisper-large-v3-turbo"), LIMIT)
        .unwrap();
    assert!(loaded.takes_vocabulary && loaded.translates);

    let words = RunRequest {
        vocabulary: vec!["Sharplight".to_string(), "DanyWhere".to_string()],
        ..Default::default()
    };
    runs.run(&[0.0; 160], &words, LIMIT).unwrap();
    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(
        sent[0].field("prompt").as_deref(),
        Some("Sharplight, DanyWhere")
    );
    assert_eq!(sent[0].field("language"), None);

    let translate = RunRequest {
        translate: true,
        ..Default::default()
    };
    let text = runs.run(&[0.0; 160], &translate, LIMIT).unwrap();
    assert_eq!(text.text, "Hello Sharplight");
    assert_eq!(stub.seen_at("/v1/audio/translations").len(), 1);
}

#[test]
fn a_busy_model_is_asked_once_more_and_then_left_to_this_computer() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let busy = Answer::json(429, r#"{"error":{"message":"busy","code":"model_busy"}}"#)
        .with_header("Retry-After", "0");
    stub.answer(
        "/v1/audio/transcriptions",
        vec![
            busy.clone(),
            Answer::json(200, r#"{"text":"zweiter Versuch"}"#),
        ],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    let text = runs
        .run(&[0.0; 160], &RunRequest::default(), LIMIT)
        .unwrap();
    assert_eq!(text.text, "zweiter Versuch");
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 2);

    stub.answer("/v1/audio/transcriptions", vec![busy]);
    let run = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(
        matches!(&run, Err(RunError::Failed(reason)) if reason.contains("429")),
        "{run:?}"
    );
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 4);
}

#[test]
fn a_failed_run_names_the_status_and_code_and_never_the_servers_words() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(
            500,
            r#"{"error":{"message":"the audio said: geheimer Satz","code":"internal_error"}}"#,
        )],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    match runs.run(&[0.0; 160], &RunRequest::default(), LIMIT) {
        Err(RunError::Failed(reason)) => {
            assert!(reason.contains("500"), "{reason}");
            assert!(reason.contains("internal_error"), "{reason}");
            assert!(!reason.contains("geheimer"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_server_that_is_gone_or_too_slow_was_not_reached_and_a_cancel_stops_the_run() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"zu spät"}"#).after(TOO_LATE)],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    // Without the limit its text would come.
    let run = runs.run(
        &[0.0; 160],
        &RunRequest::default(),
        Duration::from_millis(300),
    );
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: true, .. })),
        "{run:?}"
    );

    let seen = stub.seen_at("/v1/audio/transcriptions").len();
    let cancelled = {
        let runs = runs.clone();
        std::thread::spawn(move || runs.run(&[0.0; 160], &RunRequest::default(), LONG_LIMIT))
    };
    until("the piece is at the server", || {
        stub.seen_at("/v1/audio/transcriptions").len() > seen
    });
    runs.cancel();
    assert_eq!(cancelled.join().unwrap(), Err(RunError::Cancelled));

    // Nothing listens there.
    let base = format!("{}/v1", danywhere_core::test_ports::refused_url());
    client.set_target(SharplightTarget::from_settings(&base, KEY));
    let run = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: false, .. })),
        "{run:?}"
    );
}

#[test]
fn a_run_whose_limit_ends_after_a_refused_connection_didnt_send_the_audio() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    // The second try to connect would come only after the run's limit, as
    // on Windows, which refuses a connection only after about two seconds.
    let client =
        SharplightClient::start_connecting_again_after(Duration::from_millis(50), LONG_LIMIT);
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    // Nothing listens there.
    let base = format!("{}/v1", danywhere_core::test_ports::refused_url());
    client.set_target(SharplightTarget::from_settings(&base, KEY));
    let started = Instant::now();
    let run = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: false, .. })),
        "{run:?}"
    );
    assert!(
        started.elapsed() < SOON,
        "the run waited for its second try: {:?}",
        started.elapsed()
    );
}

/// The client against a real Sharplight server: `DANYWHERE_SHARPLIGHT_TEST_BASE`
/// (its base address), `DANYWHERE_SHARPLIGHT_TEST_KEY` and
/// `DANYWHERE_SHARPLIGHT_TEST_WAV` (16 kHz mono pcm16, German speech). Run by
/// hand: `--ignored --exact sharplight_client::tests::against_a_real_server`.
#[test]
#[ignore = "needs a Sharplight server, its key and a recording"]
fn against_a_real_server() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let client = SharplightClient::start_polling_every(Duration::from_secs(5));
    client.set_target(SharplightTarget::from_settings(
        &var("DANYWHERE_SHARPLIGHT_TEST_BASE"),
        &var("DANYWHERE_SHARPLIGHT_TEST_KEY"),
    ));
    let end = Instant::now() + Duration::from_secs(10);
    while !connected(&client) {
        assert!(
            Instant::now() < end,
            "never connected: {:?}",
            client.state()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("offer: {:?}", client.offer());

    let wav = std::fs::read(var("DANYWHERE_SHARPLIGHT_TEST_WAV")).unwrap();
    let data = wav
        .windows(4)
        .position(|window| window == b"data")
        .expect("a data chunk")
        + 8;
    let pcm: Vec<f32> = wav[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32768.0)
        .collect();

    let runs = client.runs();
    let loaded = runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    println!("loaded: {loaded:?}");
    let request = RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    };
    for round in 1..=3 {
        let started = Instant::now();
        let text = runs.run(&pcm, &request, Duration::from_secs(10)).unwrap();
        println!(
            "run {round}: {} ms, {:.1} s of audio, language {:?}: {}",
            started.elapsed().as_millis(),
            pcm.len() as f32 / 16_000.0,
            text.language,
            text.text
        );
        assert!(!text.text.trim().is_empty());
    }

    // A wrong key is refused, and says so.
    let refused = SharplightClient::start_polling_every(Duration::from_secs(5));
    refused.set_target(SharplightTarget::from_settings(
        &var("DANYWHERE_SHARPLIGHT_TEST_BASE"),
        "sl_wrong",
    ));
    let end = Instant::now() + Duration::from_secs(10);
    while refused.settings_state().status != ServerStatus::UnknownKey {
        assert!(Instant::now() < end, "never refused: {:?}", refused.state());
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("wrong key: {:?}", refused.settings_state().status);
}

fn tunnel() -> SharplightTarget {
    SharplightTarget::from_settings("http://127.0.0.1:18600/v1", KEY).unwrap()
}

fn offering(models: &[&str]) -> LinkState {
    let listed: Vec<String> = models.iter().map(|model| model.to_string()).collect();
    LinkState::Connected(Hello {
        server: "127.0.0.1".to_string(),
        version: String::new(),
        models: danywhere_core::sharplight_server::offer_of(&listed),
        limits: Limits::default(),
        post_process: danywhere_core::server_protocol::PostProcessOffer::default(),
    })
}

#[test]
fn the_log_says_where_the_server_stands_and_never_the_key() {
    let target = tunnel();
    let (level, reached) = state_line(
        &LinkState::Connecting,
        &offering(&["parakeet-ultra", "nemotron-3.5-asr-streaming-0.6b"]),
        &target,
    )
    .expect("a line once the server answers");
    assert_eq!(level, log::Level::Info);
    for part in [
        "127.0.0.1",
        "parakeet-ultra",
        "nemotron-3.5-asr-streaming-0.6b",
    ] {
        assert!(reached.contains(part), "{reached}");
    }
    let (level, refused) = state_line(
        &LinkState::Connecting,
        &LinkState::Down(Down::Refused(Refused::Unauthorized)),
        &target,
    )
    .expect("a line once the server refuses the key");
    assert_eq!(level, log::Level::Warn);
    assert!(
        refused.contains("127.0.0.1") && refused.contains("key"),
        "{refused}"
    );
    for line in [&reached, &refused] {
        assert!(!line.contains(KEY), "{line}");
    }
}

#[test]
fn a_state_that_stays_gets_no_second_line() {
    let target = tunnel();
    let offer = offering(&["parakeet-ultra"]);
    assert_eq!(state_line(&offer, &offer.clone(), &target), None);
    let refused = LinkState::Down(Down::Refused(Refused::Unauthorized));
    assert_eq!(state_line(&refused, &refused.clone(), &target), None);
}

#[test]
fn another_offer_or_another_reason_gets_a_line_of_its_own() {
    let target = tunnel();
    let more = state_line(
        &offering(&["parakeet-ultra"]),
        &offering(&["parakeet-ultra", "nemotron-3.5-asr-streaming-0.6b"]),
        &target,
    );
    assert!(more.is_some_and(|(_, line)| line.contains("nemotron")));
    let (level, busy) = state_line(
        &LinkState::Down(Down::Unreachable),
        &LinkState::Down(Down::Busy),
        &target,
    )
    .expect("a line once a server that didn't answer is busy");
    assert_eq!(level, log::Level::Warn);
    assert!(busy.contains("busy"), "{busy}");
    let gone = state_line(
        &offering(&["parakeet-ultra"]),
        &LinkState::Down(Down::Unreachable),
        &target,
    );
    assert!(gone.is_some_and(|(_, line)| line.contains("doesn't answer")));
    let foreign = state_line(
        &LinkState::Connecting,
        &LinkState::Down(Down::NotAServer),
        &target,
    );
    assert!(foreign.is_some_and(|(_, line)| line.contains("not a Sharplight server")));
}

// --- A sign-in from the app in the key's place -------------------------------

/// A sign-in for the tests: hands out `slt_1`, `slt_2`, … one per request,
/// or the fault it is told to give, after the time it is told to take.
pub(super) struct FakeSignIn {
    identity: String,
    given: std::sync::atomic::AtomicUsize,
    fault: Mutex<Option<BearerFault>>,
    takes: Mutex<Duration>,
    /// How often a token was asked for, given or not.
    pub(super) asked: std::sync::atomic::AtomicUsize,
    /// Whether the sign-in has run its time by its dates.
    ended: AtomicBool,
}

impl FakeSignIn {
    pub(super) fn new(identity: &str) -> Arc<Self> {
        Arc::new(Self {
            identity: identity.to_string(),
            given: std::sync::atomic::AtomicUsize::new(0),
            fault: Mutex::new(None),
            takes: Mutex::new(Duration::ZERO),
            asked: std::sync::atomic::AtomicUsize::new(0),
            ended: AtomicBool::new(false),
        })
    }

    /// How often a token was asked for, given or not.
    pub(super) fn tokens_asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    /// The sign-in's dates say from now on that it has run its time.
    pub(super) fn run_out(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }

    /// How many tokens were given.
    pub(super) fn tokens_given(&self) -> usize {
        self.given.load(Ordering::SeqCst)
    }

    /// Each token from now on, one asked for already too, comes only after
    /// `takes`, as one being renewed.
    pub(super) fn take(&self, takes: Duration) {
        *self.takes.lock().unwrap_or_else(PoisonError::into_inner) = takes;
    }

    pub(super) fn fail_with(&self, fault: Option<BearerFault>) {
        *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = fault;
    }
}

impl BearerSource for FakeSignIn {
    fn identity(&self) -> String {
        self.identity.clone()
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    fn bearer(&self) -> BearerFuture<'_> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let begun = Instant::now();
            let takes = || *self.takes.lock().unwrap_or_else(PoisonError::into_inner);
            while begun.elapsed() < takes() {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            if let Some(fault) = *self.fault.lock().unwrap_or_else(PoisonError::into_inner) {
                return Err(fault);
            }
            let given = self.given.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            Ok(format!("slt_{given}"))
        })
    }

    /// No renewal of its own: the next token it gives.
    fn renew_refused(&self, _token: &str) -> BearerFuture<'_> {
        self.bearer()
    }
}

/// A client polling every 50 ms, set to `stub` with the sign-in `source`.
fn signed_in_at(stub: &Stub, source: &Arc<FakeSignIn>) -> SharplightClient {
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::signed_in(
        &stub.base(),
        Arc::clone(source) as Arc<dyn BearerSource>,
    ));
    client
}

fn bearers(requests: &[super::stub::Request]) -> Vec<String> {
    requests
        .iter()
        .filter_map(|request| request.headers.get("authorization").cloned())
        .collect()
}

#[test]
fn a_signed_in_link_asks_each_time_with_a_token_the_sign_in_gives_then() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("google:sub-1");
    let client = signed_in_at(&stub, &source);
    until("connected", || connected(&client));
    until("asked twice", || stub.seen_at("/v1/models").len() >= 2);

    let asked = bearers(&stub.seen_at("/v1/models"));
    assert_eq!(asked[0], "Bearer slt_1", "{asked:?}");
    assert_eq!(asked[1], "Bearer slt_2", "{asked:?}");
}

#[test]
fn a_sign_in_that_gives_no_token_says_why_and_asks_the_server_nothing() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let source = FakeSignIn::new("github:sub-2");
    source.fail_with(Some(BearerFault::NotUnlocked));
    let client = signed_in_at(&stub, &source);
    until("refused", || {
        client.settings_state().status == ServerStatus::UnknownKey
    });
    assert!(stub.seen_at("/v1/models").is_empty());

    source.fail_with(Some(BearerFault::Unreachable));
    until("unreachable", || {
        client.settings_state().status == ServerStatus::Unreachable
    });
    source.fail_with(Some(BearerFault::Busy));
    until("busy", || {
        client.settings_state().status == ServerStatus::Busy
    });
    source.fail_with(Some(BearerFault::Expired));
    until("refused again", || {
        client.settings_state().status == ServerStatus::UnknownKey
    });
    assert!(stub.seen_at("/v1/models").is_empty());

    // Unlocked: the same sign-in, now with a token.
    source.fail_with(None);
    until("connected", || connected(&client));
    assert_eq!(bearers(&stub.seen_at("/v1/models"))[0], "Bearer slt_1");
}

#[test]
fn the_same_sign_in_set_again_is_no_new_target_and_names_no_token() {
    let base = "https://api.danywhere.net/v1";
    let one = SharplightTarget::signed_in(base, FakeSignIn::new("google:sub-1")).unwrap();
    let again = SharplightTarget::signed_in(base, FakeSignIn::new("google:sub-1")).unwrap();
    let other = SharplightTarget::signed_in(base, FakeSignIn::new("google:sub-9")).unwrap();
    let keyed = SharplightTarget::from_settings(base, "sl_test_key").unwrap();
    assert_eq!(one, again);
    assert_ne!(one, other);
    assert_ne!(one, keyed);
    assert_eq!(
        keyed,
        SharplightTarget::from_settings(base, " sl_test_key ").unwrap()
    );
    let shown = format!("{one:?} {keyed:?}");
    assert!(shown.contains("google:sub-1"), "{shown}");
    assert!(!shown.contains("sl_test_key"), "{shown}");
    assert!(SharplightTarget::signed_in("", FakeSignIn::new("google:sub-1")).is_none());
}

#[test]
fn a_piece_goes_out_with_a_token_of_the_sign_in() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"Hallo","language":"de"}"#)],
    );
    let source = FakeSignIn::new("google:sub-1");
    let client = signed_in_at(&stub, &source);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    let text = runs
        .run(&[0.0; 160], &RunRequest::default(), LIMIT)
        .unwrap();
    assert_eq!(text.text, "Hallo");
    let sent = bearers(&stub.seen_at("/v1/audio/transcriptions"));
    assert_eq!(sent.len(), 1);
    assert!(sent[0].starts_with("Bearer slt_"), "{sent:?}");

    // A sign-in the server doesn't let in sends nothing. Before the lost
    // piece below: that one has the link ask, and once the link knows the
    // server unreachable every run after it ends at once, as unreachable.
    source.fail_with(Some(BearerFault::NotUnlocked));
    assert!(matches!(
        runs.run(&[0.0; 160], &RunRequest::default(), LIMIT),
        Err(RunError::Failed(_))
    ));
    // A sign-in whose server isn't reached sends nothing, and says so.
    source.fail_with(Some(BearerFault::Unreachable));
    match runs.run(&[0.0; 160], &RunRequest::default(), LIMIT) {
        Err(RunError::Unreachable { sent, .. }) => assert!(!sent),
        other => panic!("{other:?}"),
    }
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 1);
}

/// A sign-in that has ended gives no token, and the piece asks for it
/// before anything goes out: the run says that its audio didn't go, as the
/// overlay's sign and History take it (`danywhere_core::server_sign`).
#[test]
fn a_piece_of_a_sign_in_that_has_ended_sends_nothing_and_says_so() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"Hallo","language":"de"}"#)],
    );
    let source = FakeSignIn::new("google:sub-1");
    let client = signed_in_at(&stub, &source);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    source.fail_with(Some(BearerFault::Expired));
    match runs.run(&[0.0; 160], &RunRequest::default(), LIMIT) {
        Err(RunError::Unreachable { sent, .. }) => assert!(!sent),
        other => panic!("{other:?}"),
    }
    assert!(stub.seen_at("/v1/audio/transcriptions").is_empty());
}

#[test]
fn a_run_whose_limit_ends_while_the_sign_in_renews_its_token_didnt_send_the_audio() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"Hallo","language":"de"}"#)],
    );
    let source = FakeSignIn::new("google:sub-1");
    let client = signed_in_at(&stub, &source);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    // The token comes only after the run's limit: no audio has gone out.
    source.take(Duration::from_secs(2));
    let run = runs.run(
        &[0.0; 160],
        &RunRequest::default(),
        Duration::from_millis(300),
    );
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: false, .. })),
        "{run:?}"
    );
    assert!(stub.seen_at("/v1/audio/transcriptions").is_empty());
}

/// The map of which model writes which language (`speech-models.json`
/// beside the API, the user's 242 a): Qwen3-ASR under a name of the room's,
/// reading a prompt.
pub(super) const MAP: &str = r#"{
  "format": 1,
  "models": {
    "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
    "nemotron-3.5-asr-streaming-0.6b": {"catalog_id": "nemotron-3.5-asr-streaming-0.6b", "live": true},
    "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "takes_prompt": true}
  },
  "default": {"whole": ["parakeet-ultra"], "live": ["nemotron-3.5-asr-streaming-0.6b"]},
  "languages": {"ja": {"whole": ["qwen3-asr-1.7b"]}}
}"#;

pub(super) const MAP_PATH: &str = "/danywhere/speech-models.json";

#[test]
fn a_map_beside_the_api_brings_a_model_the_apps_table_doesnt_know() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"qwen3-asr-1.7b"},{"id":"nemotron-3.5-asr-streaming-0.6b"}]}"#,
        )],
    );
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"こんにちは"}"#)],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));

    let state = client.settings_state();
    assert_eq!(state.text_models, vec!["Qwen3-ASR-1.7B".to_string()]);
    let map = state.speech_models.expect("a map");
    assert!(map.from_server);
    // Parakeet is in the file, but the room doesn't list it.
    assert!(map.model_of("parakeet-ultra").is_none());
    assert_eq!(
        map.languages.get("ja").map(|choice| choice.whole.clone()),
        Some(vec!["qwen3-asr-1.7b".to_string()])
    );
    // The file is no part of the API: it goes without the key.
    let asked = stub.seen_at(MAP_PATH);
    assert!(!asked.is_empty());
    assert_eq!(asked[0].headers.get("authorization"), None);

    // A run asks for it by the room's name and sends the word lists.
    let runs = client.runs();
    let loaded = runs.load(&file_of("Qwen3-ASR-1.7B"), LIMIT).unwrap();
    assert!(loaded.takes_vocabulary && !loaded.translates);
    let words = RunRequest {
        vocabulary: vec!["DanyWhere".to_string()],
        ..Default::default()
    };
    runs.run(&[0.0; 160], &words, LIMIT).unwrap();
    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent[0].field("model").as_deref(), Some("qwen3-asr-1.7b"));
    assert_eq!(sent[0].field("prompt").as_deref(), Some("DanyWhere"));
}

/// The map as it stands beside api.danywhere.net (read 2026-12-11 19:18):
/// Qwen3-ASR is to be told the language.
const MAP_WITH_NEEDS_LANGUAGE: &str = r#"{
  "format": 1,
  "models": {
    "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
    "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "needs_language": true}
  },
  "default": {"whole": ["parakeet-ultra"]},
  "languages": {"ja": {"whole": ["qwen3-asr-1.7b"]}}
}"#;

#[test]
fn a_model_the_map_marks_says_at_its_load_that_it_needs_its_language_told() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"qwen3-asr-1.7b"},{"id":"parakeet-ultra"}]}"#,
        )],
    );
    stub.answer(MAP_PATH, vec![Answer::json(200, MAP_WITH_NEEDS_LANGUAGE)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"你好"}"#)],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));

    let runs = client.runs();
    let parakeet = runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    assert!(!parakeet.needs_language, "the map doesn't mark Parakeet");
    let qwen = runs.load(&file_of("Qwen3-ASR-1.7B"), LIMIT).unwrap();
    assert!(qwen.needs_language, "the map marks Qwen");

    // The language the app plans for it goes out with the run.
    let chinese = RunRequest {
        language: Some("zh".to_string()),
        ..Default::default()
    };
    runs.run(&[0.0; 160], &chinese, LIMIT).unwrap();
    let sent = stub.seen_at("/v1/audio/transcriptions");
    assert_eq!(sent[0].field("model").as_deref(), Some("qwen3-asr-1.7b"));
    assert_eq!(sent[0].field("language").as_deref(), Some("zh"));
}

#[test]
fn without_a_map_the_apps_own_applies_with_parakeet_writing() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let map = client.settings_state().speech_models.expect("a map");
    assert!(!map.from_server);
    assert_eq!(map.default.whole, vec!["parakeet-ultra".to_string()]);
    assert!(!stub.seen_at(MAP_PATH).is_empty(), "the file was asked for");
}

#[test]
fn a_map_that_can_no_longer_be_read_leaves_the_last_one_in_place() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"qwen3-asr-1.7b"}]}"#,
        )],
    );
    stub.answer(
        MAP_PATH,
        vec![
            Answer::json(200, MAP),
            Answer::json(200, r#"{"format": 2}"#),
            Answer::json(404, r#"{"error":"gone"}"#),
        ],
    );
    let client =
        SharplightClient::start_reading_the_map_every(Duration::from_millis(50), Duration::ZERO);
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    // The fourth ask means the poll of the third answer has ended.
    until("the file asked for four times", || {
        stub.seen_at(MAP_PATH).len() >= 4
    });
    let state = client.settings_state();
    let map = state.speech_models.expect("a map");
    assert!(map.from_server, "the file's map stays");
    assert_eq!(state.text_models, vec!["Qwen3-ASR-1.7B".to_string()]);
}

#[test]
fn another_server_doesnt_keep_the_map_of_the_one_before() {
    let first = Stub::start();
    first.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"qwen3-asr-1.7b"},{"id":"parakeet-ultra"}]}"#,
        )],
    );
    first.answer(MAP_PATH, vec![Answer::json(200, MAP)]);
    let second = Stub::start();
    second.answer(
        "/v1/models",
        vec![Answer::json(
            200,
            r#"{"object":"list","data":[{"id":"qwen3-asr-1.7b"},{"id":"parakeet-ultra"}]}"#,
        )],
    );
    let client = client_at(&first);
    until("the first server's map", || {
        client
            .settings_state()
            .speech_models
            .is_some_and(|map| map.from_server)
    });
    client.set_target(SharplightTarget::from_settings(&second.base(), KEY));
    until("the second server asked for its file", || {
        !second.seen_at(MAP_PATH).is_empty() && connected(&client)
    });
    let state = client.settings_state();
    assert!(!state.speech_models.expect("a map").from_server);
    assert_eq!(state.text_models, vec!["parakeet-ultra".to_string()]);
}

// User, 2026-12-11, 225 b: post-processing through the signed-in Sharplight
// server, with its chat models.

/// DanyWhere's own server's list as it read on 2026-12-11: each model under
/// its file's name and under its short name, with its kind.
pub(super) const MODELS_WITH_KINDS: &str = r#"{"object":"list","data":[
    {"id":"catalog.gemma-4-12b-it-qat.q4-0-gguf","object":"model","sharplight":{"kind":"chat","state":"loaded"}},
    {"id":"catalog.parakeet-ultra.f16-safetensors","object":"model","sharplight":{"kind":"task","state":"loaded"}},
    {"id":"gemma-4-12b","object":"model","sharplight":{"kind":"chat","state":"loaded"}},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model","sharplight":{"kind":"task","state":"loaded"}},
    {"id":"parakeet-ultra","object":"model","sharplight":{"kind":"task","state":"loaded"}}]}"#;

pub(super) fn gemma_offer(server: &str) -> danywhere_core::post_process_place::ServerOffer {
    danywhere_core::post_process_place::ServerOffer {
        server: server.to_string(),
        post_process: danywhere_core::server_protocol::PostProcessOffer {
            models: vec![danywhere_core::server_protocol::OfferedLlm {
                id: "gemma-4-12b".to_string(),
            }],
            // The app builds the requests to a Sharplight server itself.
            knows: danywhere_core::server_protocol::PostProcessOffer::known_requirements(),
            ..Default::default()
        },
    }
}

#[test]
fn the_link_says_what_the_server_post_processes_with() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS_WITH_KINDS)]);
    let client = client_at(&stub);
    until("connected", || connected(&client));

    let state = client.settings_state();
    assert_eq!(state.post_process_models, vec!["gemma-4-12b".to_string()]);
    assert!(state.post_process_forwards.is_empty());
    // The speech models stay as they were.
    assert_eq!(state.text_models, vec!["parakeet-ultra".to_string()]);
    assert_eq!(client.post_process_offer(), Some(gemma_offer("127.0.0.1")));
}

#[test]
fn a_link_that_reaches_no_server_offers_no_post_processing() {
    // None set.
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    assert_eq!(client.post_process_offer(), None);
    // One that refuses the key.
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(401, r#"{"error":{"code":"unauthorized"}}"#)],
    );
    let refused = client_at(&stub);
    until("refused", || {
        refused.settings_state().status == ServerStatus::UnknownKey
    });
    assert_eq!(refused.post_process_offer(), None);
}

#[test]
fn whoever_waits_for_the_offer_gets_it_once_the_server_answers() {
    let stub = Stub::start();
    stub.answer(
        "/v1/models",
        vec![Answer::json(200, MODELS_WITH_KINDS).after(Duration::from_millis(200))],
    );
    let client = client_at(&stub);
    let offer = danywhere_core::runtime::block_on(client.post_process_offer_within(SOON));
    assert_eq!(offer, Some(gemma_offer("127.0.0.1")));

    // A server that refuses: the wait ends at its limit, without an offer.
    let other = Stub::start();
    other.answer(
        "/v1/models",
        vec![Answer::json(401, r#"{"error":{"code":"unauthorized"}}"#)],
    );
    let refused = client_at(&other);
    let started = Instant::now();
    let offer = danywhere_core::runtime::block_on(
        refused.post_process_offer_within(Duration::from_millis(300)),
    );
    assert_eq!(offer, None);
    assert!(
        started.elapsed() >= Duration::from_millis(250),
        "{:?}",
        started.elapsed()
    );

    // None set: nothing to wait for.
    let unset = SharplightClient::start_polling_every(Duration::from_millis(50));
    let started = Instant::now();
    let offer = danywhere_core::runtime::block_on(unset.post_process_offer_within(LONG_LIMIT));
    assert_eq!(offer, None);
    assert!(started.elapsed() < SOON, "{:?}", started.elapsed());
}

#[test]
fn a_chat_goes_to_the_servers_base_with_the_key_or_the_token_the_sign_in_gives_now() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS_WITH_KINDS)]);
    let keyed = client_at(&stub);
    let access = danywhere_core::runtime::block_on(keyed.chat_access()).unwrap();
    assert_eq!(access.base, stub.base());
    assert_eq!(access.bearer.as_deref(), Some(KEY));
    // Never the key in what is logged of it.
    assert!(!format!("{access:?}").contains(KEY));

    let source = FakeSignIn::new("google:sub-3");
    let signed_in = signed_in_at(&stub, &source);
    let first = danywhere_core::runtime::block_on(signed_in.chat_access()).unwrap();
    let second = danywhere_core::runtime::block_on(signed_in.chat_access()).unwrap();
    // A token asked for each request, as the sign-in gives it then.
    assert!(first.bearer.as_deref().unwrap().starts_with("slt_"));
    assert_ne!(first.bearer, second.bearer);

    source.fail_with(Some(BearerFault::NotUnlocked));
    assert_eq!(
        danywhere_core::runtime::block_on(signed_in.chat_access()).err(),
        Some(ChatAccessFault::SignIn(BearerFault::NotUnlocked))
    );

    let unset = SharplightClient::start_polling_every(Duration::from_millis(50));
    assert_eq!(
        danywhere_core::runtime::block_on(unset.chat_access()).err(),
        Some(ChatAccessFault::NoServer)
    );
}

/// DanyWhere (user, 2026-12-12, 284 a): a dictation's pieces and its
/// post-processing find the link's connection open: a dictation that finds
/// the last ask fresh ([`SharplightClient::before_use`]) finds the
/// connection of that ask still open.
#[test]
fn the_link_keeps_a_connection_open_longer_than_a_dictation_counts_its_last_ask_fresh() {
    assert!(KEEP_OPEN > Rhythm::APP.fresh_for_use);
}

/// How often the stub was asked for its model list.
pub(super) fn models_asked(stub: &Stub) -> usize {
    stub.seen_at("/v1/models").len()
}

/// `client` set to `stub` with the test key.
fn set_to(client: SharplightClient, stub: &Stub) -> SharplightClient {
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    client
}

/// A link in `rhythm` on a clock the test moves, keeping nothing on disk,
/// set to `stub` with the test key.
fn moved_at(rhythm: Rhythm, stub: &Stub) -> (SharplightClient, LinkClock) {
    let (client, clock) = SharplightClient::start_moved(rhythm, None);
    (set_to(client, stub), clock)
}

/// A server the link doesn't reach is asked again soon, and then less and
/// less often: in the app's rhythm, after 5 s first and every five minutes
/// at the longest.
#[test]
fn a_link_that_reaches_no_server_asks_less_and_less_often() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    let (client, clock) = moved_at(Rhythm::APP, &stub);
    until("down", || matches!(client.state(), LinkState::Down(_)));
    pass(&client, &clock, Duration::from_secs(8 * 60));
    let first_half = models_asked(&stub);
    pass(&client, &clock, Duration::from_secs(8 * 60));
    let second_half = models_asked(&stub) - first_half;
    assert_eq!(
        first_half, 7,
        "asked {first_half} times in the first 8 minutes; at 0, 5, 15, 35, 75, 155 and 315 s are 7"
    );
    assert_eq!(
        second_half, 2,
        "asked {second_half} times in the next 8 minutes; at 615 and 915 s are 2"
    );
}

/// A dictation about to use the server has the link ask first when its
/// last ask is older than `fresh_for_use`, so the dictation finds a
/// connection open and what the server offers now; after a fresh one it
/// asks nothing.
#[test]
fn a_dictation_about_to_use_the_server_has_the_link_ask_when_its_last_ask_is_old() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let (client, clock) = moved_at(Rhythm::APP, &stub);
    until("connected", || connected(&client));
    assert_eq!(models_asked(&stub), 1);

    pass(&client, &clock, FRESH_FOR_USE - Duration::from_secs(1));
    client.before_use();
    settled(&client);
    assert_eq!(
        models_asked(&stub),
        1,
        "the last ask is fresh: nothing asked"
    );

    pass(&client, &clock, Duration::from_secs(1));
    client.before_use();
    until("asked before the dictation", || models_asked(&stub) == 2);
    client.before_use();
    pass(&client, &clock, FRESH_FOR_USE - Duration::from_secs(1));
    client.before_use();
    pass(&client, &clock, Duration::from_secs(60 * 60));
    assert_eq!(models_asked(&stub), 2, "asked a moment ago: nothing more");
}

/// The same server set again counts as a reason to ask once the rhythm's
/// gap is over, and not within it.
#[test]
fn the_same_server_set_again_asks_once_the_gap_is_over() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let (client, clock) = moved_at(Rhythm::APP, &stub);
    until("connected", || connected(&client));
    assert_eq!(models_asked(&stub), 1);

    pass(&client, &clock, ASK_GAP - Duration::from_secs(1));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    pass(&client, &clock, Duration::from_secs(60 * 60));
    assert_eq!(models_asked(&stub), 1, "within the gap: nothing asked");

    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("the same server set again asks", || {
        models_asked(&stub) == 2
    });
    settled(&client);
    assert_eq!(models_asked(&stub), 2);
}

/// A task on the link's runtime gives what it gives.
#[test]
fn a_task_on_the_link_gives_what_it_gives() {
    let client = SharplightClient::start_polling_every(Duration::from_secs(60));
    assert_eq!(
        danywhere_core::runtime::block_on(client.on_link(async { 7 })),
        Some(7)
    );
}

/// Whoever stops waiting for a task on the link's runtime ends it, as a
/// post-processing whose time ran out drops its request at the server.
#[test]
fn whoever_stops_waiting_for_a_task_on_the_link_ends_it() {
    struct Ended(Arc<AtomicBool>);
    impl Drop for Ended {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let client = SharplightClient::start_polling_every(Duration::from_secs(60));
    let ended = Arc::new(AtomicBool::new(false));
    let guard = Ended(Arc::clone(&ended));
    let waiting = client.on_link(async move {
        let _guard = guard;
        std::future::pending::<()>().await;
    });
    // The task has begun before its waiter goes.
    std::thread::sleep(Duration::from_millis(50));
    drop(waiting);
    until("the task has ended", || ended.load(Ordering::SeqCst));
}

/// Escape while the piece waits to be sent once more to a busy server: the
/// person ended it, so nothing says that the server refused it, and the
/// link doesn't ask for it.
#[test]
fn escape_during_the_wait_for_a_busy_server_keeps_no_reason() {
    let stub = Stub::start();
    let (client, runs) = runs_at(
        &stub,
        vec![Answer::json(429, "{}").with_header("Retry-After", "3600")],
    );
    let run = {
        let runs = runs.clone();
        std::thread::spawn(move || runs.run(&[0.0; 160], &RunRequest::default(), LONG_LIMIT))
    };
    until("the piece is at the server", || {
        !stub.seen_at("/v1/audio/transcriptions").is_empty()
    });
    // The answer is read a moment after the stub saw the piece.
    std::thread::sleep(Duration::from_millis(200));

    runs.cancel();

    assert_eq!(run.join().unwrap(), Err(RunError::Cancelled));
    assert_eq!(client.refused_piece(), None);
    assert_eq!(stub.seen_at("/v1/audio/transcriptions").len(), 1);
}

/// A piece nothing else runs that something refused waits for the link's
/// ask, so the dictation's end names why: Escape ends that wait at once,
/// also where the ask hangs.
#[test]
fn escape_ends_the_wait_for_the_links_ask_after_a_refused_piece() {
    let stub = Stub::start();
    let (_client, runs) = runs_at(&stub, vec![Answer::html(200)]);
    // From now on the model list hangs: the link's ask takes its limit.
    stub.answer(
        "/v1/models",
        vec![Answer::json(200, MODELS).after(Duration::from_secs(600))],
    );
    let request = RunRequest {
        only_there: true,
        ..Default::default()
    };
    let running = runs.clone();
    let started = Instant::now();
    let run = std::thread::spawn(move || running.run(&[0.0; 16_000], &request, LONG_LIMIT));
    until("the piece went out", || {
        !stub.seen_at("/v1/audio/transcriptions").is_empty()
    });
    std::thread::sleep(Duration::from_millis(200));
    runs.cancel();
    let cancelled = Instant::now();
    assert_eq!(run.join().unwrap(), Err(RunError::Cancelled));
    assert!(
        cancelled.elapsed() < SOON,
        "Escape waited {:?} (the run took {:?})",
        cancelled.elapsed(),
        started.elapsed()
    );
}

/// What a piece was refused for is that dictation's: it never shows as
/// the link being down, and it ends once an ask reaches the server where
/// the link had it down, so nothing says "not reached" of a server that
/// writes again.
#[test]
fn a_kept_piece_reason_ends_once_the_server_is_reached_again() {
    let stub = Stub::start();
    let (client, runs) = runs_at(&stub, vec![Answer::html(200)]);
    let _ = runs.run(&[0.0; 16_000], &RunRequest::default(), LIMIT);
    until("the piece's reason is kept", || {
        client.refused_piece() == Some(ServerDown::Unreachable)
    });
    assert_eq!(client.last_down(), None);
    assert_eq!(client.down(), None);
    stub.answer("/v1/models", vec![Answer::json(502, "{}")]);
    until("down", || !connected(&client));
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    until("back", || connected(&client));
    assert_eq!(client.refused_piece(), None);
}

/// What a piece was refused for is its own dictation's: the next
/// dictation's start ends it, and so does a piece the server wrote while it
/// was spoken.
#[test]
fn a_kept_piece_reason_ends_with_the_next_start_and_with_a_piece_written_while_spoken() {
    const BUSY: &str = r#"{"error":{"code":"rate_limit_exceeded"}}"#;
    let stub = Stub::start();
    let (client, runs) = runs_at(&stub, vec![Answer::json(429, BUSY)]);
    let _ = runs.run(&[0.0; 16_000], &RunRequest::default(), LIMIT);
    until("the piece's reason is kept", || {
        client.refused_piece() == Some(ServerDown::Busy)
    });

    client.before_use();
    assert_eq!(client.refused_piece(), None, "the next dictation's start");

    let _ = runs.run(&[0.0; 16_000], &RunRequest::default(), LIMIT);
    until("the piece's reason is kept again", || {
        client.refused_piece() == Some(ServerDown::Busy)
    });
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"geschrieben"}"#)],
    );
    let mut ahead = runs.begin_run(480_000).expect("audio while it is spoken");
    ahead.feed(&[0.0; 16_000]);
    let text = ahead.finish(&RunRequest::default(), LIMIT).unwrap();
    assert_eq!(text.text, "geschrieben");
    assert_eq!(client.refused_piece(), None, "a piece written while spoken");
}

/// A piece of a model whose files are here goes out exactly where the
/// core's rule says so, the rule the overlay's sign asks
/// (`danywhere_core::server_sign::run_hands_audio`): with the link down for
/// any reason it sends nothing and ends at once, so this computer runs the
/// audio; with the server answering it goes out.
#[test]
fn a_piece_of_a_model_whose_files_are_here_goes_out_by_the_cores_rule() {
    use danywhere_core::server_sign::run_hands_audio;
    const BUSY: &str = r#"{"error":{"code":"rate_limit_exceeded"}}"#;
    let mut downs = Vec::new();
    for answer in [
        None,
        Some(Answer::json(429, BUSY)),
        Some(Answer::json(401, "{}")),
        Some(Answer::json(502, "{}")),
    ] {
        let stub = Stub::start();
        let (client, runs) = runs_at(
            &stub,
            vec![Answer::json(200, r#"{"text":"Hallo","language":"de"}"#)],
        );
        if let Some(answer) = answer {
            stub.answer("/v1/models", vec![answer]);
            // The same server set again, past the gap, is asked again.
            std::thread::sleep(Duration::from_millis(400));
            client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
            until("the link found the server away", || {
                client.last_down().is_some()
            });
        }
        let down = client.last_down();
        downs.push(down);
        let hands = run_hands_audio(ServerKind::Sharplight, down, false);
        let begun = Instant::now();
        let run = runs.run(&[0.0; 160], &RunRequest::default(), LONG_LIMIT);
        let sent = stub.seen_at("/v1/audio/transcriptions").len();
        if hands {
            assert_eq!(
                run.map(|text| text.text),
                Ok("Hallo".to_string()),
                "{down:?}"
            );
            assert_eq!(sent, 1, "{down:?}");
        } else {
            assert!(
                matches!(run, Err(RunError::Unreachable { sent: false, .. })),
                "{down:?}: {run:?}"
            );
            assert_eq!(sent, 0, "{down:?}");
            assert!(begun.elapsed() < SOON, "{down:?}");
        }
    }
    assert_eq!(
        downs,
        vec![
            None,
            Some(ServerDown::Busy),
            Some(ServerDown::Unauthorized),
            Some(ServerDown::Unreachable)
        ]
    );
}

/// A sign-in whose dates have run out hands the server nothing by the
/// core's rule, before the link has asked and found it ended: a piece of a
/// model whose files are here asks for no token and ends at once, as the
/// overlay's sign shows no cloud for it.
#[test]
fn a_piece_of_a_sign_in_whose_dates_ran_out_asks_for_no_token_where_the_files_are_here() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        "/v1/audio/transcriptions",
        vec![Answer::json(200, r#"{"text":"Hallo","language":"de"}"#)],
    );
    let source = FakeSignIn::new("google:sub-1");
    let client = SharplightClient::start_polling_every(Duration::from_secs(60));
    client.set_target(SharplightTarget::signed_in(
        &stub.base(),
        Arc::clone(&source) as Arc<dyn BearerSource>,
    ));
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();
    source.run_out();
    let asked = source.tokens_asked();
    assert!(!danywhere_core::server_sign::run_hands_audio(
        ServerKind::Sharplight,
        client.last_down(),
        true
    ));
    let run = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: false, .. })),
        "{run:?}"
    );
    assert_eq!(source.tokens_asked(), asked, "no token asked for");
    assert!(stub.seen_at("/v1/audio/transcriptions").is_empty());
}

/// DanyWhere: the map is read with one borrow of the link's state: a
/// second borrow while a change waits for the first stands behind the
/// change, which stands behind the first, and neither moves again.
#[test]
fn the_map_is_read_while_the_links_state_changes() {
    let client = SharplightClient::start();
    client
        .0
        .status
        .send_modify(|status| status.state = offering(&["parakeet-ultra"]));
    // Half a second of changes and reads as fast as they go: a second
    // borrow met a waiting change within microseconds.
    let until = Instant::now() + Duration::from_millis(500);
    let changes = {
        let client = client.clone();
        std::thread::spawn(move || {
            while Instant::now() < until {
                // Connected each time: the link, which has no target, sets
                // itself off meanwhile.
                client
                    .0
                    .status
                    .send_modify(|status| status.state = offering(&["parakeet-ultra"]));
            }
        })
    };
    let (done, finished) = std::sync::mpsc::channel();
    {
        let client = client.clone();
        std::thread::spawn(move || {
            let mut read = 0u64;
            while Instant::now() < until {
                if client.speech_map().is_some() {
                    read += 1;
                }
            }
            let _ = done.send(read);
        });
    }
    let read = finished.recv_timeout(SOON);
    assert!(
        read.is_ok_and(|read| read > 0),
        "reading the map stood still behind a change of the link's state: {read:?}"
    );
    changes.join().unwrap();
}

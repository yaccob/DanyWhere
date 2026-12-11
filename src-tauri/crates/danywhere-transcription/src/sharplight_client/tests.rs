use super::stub::{Answer, Stub};
use super::*;
use crate::server_client::ServerStatus;
use danywhere_core::recognition::{LoadRequest, RunEngine, RunError, RunRequest};
use danywhere_core::speech_server::ServerLink;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model","sharplight":{"kind":"task"}},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"},
    {"id":"gemma-4-12b","object":"model","sharplight":{"kind":"chat"}}]}"#;

const KEY: &str = "sl_test_key";

/// A client polling every 50 ms, set to `stub` with the test key.
fn client_at(stub: &Stub) -> SharplightClient {
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    client
}

/// Waits until `told` holds, two seconds at most.
fn until(what: &str, told: impl Fn() -> bool) {
    until_within(what, Duration::from_secs(2), told);
}

/// How long a test waits for what follows a port nobody listens on: Windows
/// refuses a connection to it only after about two seconds, Linux and macOS
/// at once.
const REFUSED_WITHIN: Duration = Duration::from_secs(10);

/// Waits until `told` holds, `within` at most.
fn until_within(what: &str, within: Duration, told: impl Fn() -> bool) {
    let end = Instant::now() + within;
    while !told() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn connected(client: &SharplightClient) -> bool {
    matches!(client.state(), LinkState::Connected(_))
}

fn file(name: &str) -> LoadRequest {
    LoadRequest {
        model: PathBuf::from(format!("/models/{name}")),
        cpu_only: false,
    }
}

/// The file the catalog's model `catalog_id` is downloaded as.
fn file_of(catalog_id: &str) -> LoadRequest {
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

const LIMIT: Duration = Duration::from_secs(3);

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

    // Nothing listens on a port that was just free.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", free.local_addr().unwrap());
    drop(free);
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

    // The front answers for a server behind it that is gone or restarts.
    for status in [502, 503, 504] {
        let front = Stub::start();
        front.answer(
            "/v1/models",
            vec![Answer::json(status, r#"{"error":"upstream"}"#)],
        );
        client.set_target(SharplightTarget::from_settings(&front.base(), KEY));
        until(&format!("{status}: unreachable"), || {
            client.settings_state().status == ServerStatus::Unreachable
        });
    }

    // Once the server answers, it is there again.
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("there again", || connected(&client));
}

#[test]
fn whoever_asked_is_told_each_time_the_links_state_changes() {
    let stub = Stub::start();
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    let changes = Arc::new(Mutex::new(0_usize));
    {
        let changes = Arc::clone(&changes);
        client.when_state_changes(move || {
            *changes.lock().unwrap_or_else(PoisonError::into_inner) += 1
        });
    }
    let count = || *changes.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(count(), 0, "no server is set, and nothing changed");

    // A server is set (connecting), and it answers (connected).
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || connected(&client));
    until("told of the server", || count() >= 1);
    // Polls that answer as before change no state.
    std::thread::sleep(Duration::from_millis(100));
    let there = count();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(count(), there, "a server that answers alike tells nothing");

    // It stops knowing the key.
    stub.answer(
        "/v1/models",
        vec![Answer::json(401, r#"{"error":{"code":"invalid_api_key"}}"#)],
    );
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
        vec![Answer::json(200, r#"{"text":"zu spät"}"#).after(Duration::from_secs(2))],
    );
    let client = client_at(&stub);
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    let started = Instant::now();
    let run = runs.run(
        &[0.0; 160],
        &RunRequest::default(),
        Duration::from_millis(300),
    );
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: true, .. })),
        "{run:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(1));

    let cancelled = {
        let runs = runs.clone();
        std::thread::spawn(move || runs.run(&[0.0; 160], &RunRequest::default(), LIMIT))
    };
    std::thread::sleep(Duration::from_millis(200));
    runs.cancel();
    assert_eq!(cancelled.join().unwrap(), Err(RunError::Cancelled));

    // Nothing listens there any more.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", free.local_addr().unwrap());
    drop(free);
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
    let client = SharplightClient::start_connecting_again_after(
        Duration::from_millis(50),
        Duration::from_secs(5),
    );
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || connected(&client));
    let runs = client.runs();
    runs.load(&file_of("parakeet-ultra"), LIMIT).unwrap();

    // Nothing listens there any more.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", free.local_addr().unwrap());
    drop(free);
    client.set_target(SharplightTarget::from_settings(&base, KEY));
    let started = Instant::now();
    let run = runs.run(&[0.0; 160], &RunRequest::default(), LIMIT);
    assert!(
        matches!(run, Err(RunError::Unreachable { sent: false, .. })),
        "{run:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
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
        post_process: PostProcessOffer::default(),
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

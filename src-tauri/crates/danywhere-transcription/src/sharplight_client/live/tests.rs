use super::super::stub::{Answer, Stub};
use crate::server_client::LinkState;
use crate::sharplight_client::{SharplightClient, SharplightTarget};
use danywhere_core::speech_engine::{SpeechEngine, StreamRequest, StreamSink, StreamUpdate};
use danywhere_core::speech_server::ServerLink;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MODELS: &str = r#"{"object":"list","data":[
    {"id":"parakeet-ultra","object":"model"},
    {"id":"nemotron-3.5-asr-streaming-0.6b","object":"model"},
    {"id":"gemma-4-12b","object":"model"}]}"#;

const KEY: &str = "sl_test_key";
const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
const LIVE: &str = "/v1/audio/transcriptions";

const BUSY: &str = r#"{"error":{"message":"Every live transcription of the model 'nemotron-3.5-asr-streaming-0.6b' is in use (1); retry later.","type":"rate_limit_error","param":null,"code":"model_busy"}}"#;

/// Waits until `told` holds, two seconds at most.
fn until(what: &str, told: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !told() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A client of `stub`, whose model list is `models` and whose live words
/// answer `live`, once it offers what the list names.
fn client_of(stub: &Stub, models: &str, live: Vec<Answer>) -> SharplightClient {
    stub.answer("/v1/models", vec![Answer::json(200, models)]);
    stub.answer(LIVE, live);
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || {
        matches!(client.state(), LinkState::Connected(_))
    });
    client
}

type Kept = Arc<Mutex<Vec<StreamUpdate>>>;

/// A sink that keeps the updates it gets.
fn kept() -> (StreamSink, Kept) {
    let got = Arc::new(Mutex::new(Vec::new()));
    let sink = {
        let got = Arc::clone(&got);
        Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
    };
    (sink, got)
}

fn updates(got: &Kept) -> Vec<StreamUpdate> {
    got.lock().unwrap().clone()
}

fn german() -> StreamRequest {
    StreamRequest {
        language: Some("de".to_string()),
    }
}

/// 100 ms of audio, the same sample throughout: the `n`th chunk.
fn chunk(n: u8) -> Vec<f32> {
    vec![f32::from(n) / 10.0; 1600]
}

/// `pcm` as the server is to get it: 16-bit samples, little-endian.
fn pcm16(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|sample| ((sample * 32767.0).round() as i16).to_le_bytes())
        .collect()
}

fn final_(text: &str) -> StreamUpdate {
    StreamUpdate::Final(text.to_string())
}

fn partial(text: &str) -> StreamUpdate {
    StreamUpdate::Partial(text.to_string())
}

#[test]
fn the_servers_words_reach_the_sink_as_it_confirms_them() {
    let stub = Stub::start();
    let client = client_of(
        &stub,
        MODELS,
        vec![Answer::live(&[
            (
                0,
                r#"{"type":"session.created","session":{"language":"de"}}"#,
            ),
            (
                3200,
                r#"{"type":"transcript.final","text":"Das ist ein","start":0.24,"end":0.56,"words":[],"language":"de","received":1}"#,
            ),
            (
                3200,
                r#"{"type":"transcript.partial","text":" Test","words":[],"language":"de","received":1}"#,
            ),
            (
                6400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"Das ist ein Test","code":"bad_audio"}}"#,
            ),
            (
                6400,
                r#"{"type":"transcript.final","text":" Test der","words":[],"received":2}"#,
            ),
            (
                6400,
                r#"{"type":"transcript.partial","text":"","words":[],"received":2}"#,
            ),
            (
                6400,
                r#"{"type":"transcript.done","text":"Das ist ein Test der"}"#,
            ),
        ])],
    );
    let (sink, got) = kept();
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream");
    stream.feed(&chunk(1));
    stream.feed(&chunk(2));
    until("four updates", || updates(&got).len() == 4);
    assert_eq!(
        updates(&got),
        vec![
            final_("Das ist ein"),
            partial(" Test"),
            final_(" Test der"),
            partial(""),
        ]
    );

    // The server was asked with the key, the model, the language, the
    // audio's format and the interval of its updates, and got the audio as
    // 16-bit samples in order.
    let asked = stub.seen_at(LIVE);
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].path,
        "/v1/audio/transcriptions?model=nemotron-3.5-asr-streaming-0.6b&language=de\
         &input_audio_format=pcm16&input_sample_rate=16000&update_interval=0.32"
    );
    assert_eq!(
        asked[0].headers.get("authorization"),
        Some(&format!("Bearer {KEY}"))
    );
    let live = stub.live();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].audio, [pcm16(&chunk(1)), pcm16(&chunk(2))].concat());
}

#[test]
fn audio_fed_while_the_websocket_opens_reaches_the_server_in_order() {
    let stub = Stub::start();
    let client = client_of(&stub, MODELS, Vec::new());
    // The WebSocket opens only once the test says so, after all is fed:
    // feeding that waited for the server would never end.
    let (open, opens) = std::sync::mpsc::channel::<()>();
    let opens = Mutex::new(opens);
    stub.handle(
        LIVE,
        Arc::new(move |_| {
            let _ = opens.lock().unwrap().recv_timeout(Duration::from_secs(60));
            Answer::live(&[(
                9600,
                r#"{"type":"transcript.final","text":"eins zwei drei"}"#,
            )])
        }),
    );
    let (sink, got) = kept();
    let mut stream = client
        .streams_within(PREVIEW, Duration::from_secs(60))
        .begin_stream(&german(), sink)
        .expect("a stream");
    let begun = Instant::now();
    for n in 1..=3 {
        stream.feed(&chunk(n));
    }
    assert!(
        begun.elapsed() < Duration::from_secs(30),
        "feeding waited for the server: {:?}",
        begun.elapsed()
    );
    assert!(stub.live().is_empty(), "no WebSocket is open yet");
    open.send(()).unwrap();
    until("the words", || {
        updates(&got) == vec![final_("eins zwei drei")]
    });
    assert_eq!(
        stub.live()[0].audio,
        [pcm16(&chunk(1)), pcm16(&chunk(2)), pcm16(&chunk(3))].concat()
    );
}

#[test]
fn a_busy_model_shows_no_words_and_the_next_recording_asks_again() {
    let stub = Stub::start();
    let client = client_of(
        &stub,
        MODELS,
        vec![
            Answer::json(429, BUSY).with_header("Retry-After", "1"),
            Answer::live(&[(3200, r#"{"type":"transcript.final","text":"Hallo"}"#)]),
        ],
    );
    let streams = client.streams(PREVIEW);
    let (sink, refused) = kept();
    let mut stream = streams.begin_stream(&german(), sink).expect("a stream");
    stream.feed(&chunk(1));
    until("asked", || stub.seen_at(LIVE).len() == 1);
    std::thread::sleep(Duration::from_millis(200));
    stream.feed(&chunk(2));
    assert!(updates(&refused).is_empty());
    assert!(stub.live().is_empty(), "no WebSocket opened");
    drop(stream);

    let (sink, got) = kept();
    let mut stream = streams.begin_stream(&german(), sink).expect("a stream");
    stream.feed(&chunk(1));
    until("the words", || updates(&got) == vec![final_("Hallo")]);
    assert!(updates(&refused).is_empty());
}

#[test]
fn a_websocket_the_server_keeps_waiting_is_given_up_within_the_limit() {
    let stub = Stub::start();
    // Without the limit the words would come after 800 ms.
    let client = client_of(
        &stub,
        MODELS,
        vec![
            Answer::live(&[(0, r#"{"type":"transcript.final","text":"zu spät"}"#)])
                .after(Duration::from_millis(800)),
        ],
    );
    let (sink, got) = kept();
    let mut stream = client
        .streams_within(PREVIEW, Duration::from_millis(200))
        .begin_stream(&german(), sink)
        .expect("a stream");
    stream.feed(&chunk(1));
    std::thread::sleep(Duration::from_millis(1300));
    stream.feed(&chunk(2));
    std::thread::sleep(Duration::from_millis(100));
    assert!(updates(&got).is_empty(), "{:?}", updates(&got));
    assert!(
        stub.live().iter().all(|live| live.audio.is_empty()),
        "audio went out after the limit"
    );
}

#[test]
fn a_dropped_stream_closes_its_websocket_without_confirming_the_rest() {
    let stub = Stub::start();
    let client = client_of(
        &stub,
        MODELS,
        vec![Answer::live(&[
            (3200, r#"{"type":"transcript.final","text":"Das ist"}"#),
            (3200, r#"{"type":"transcript.partial","text":" ein"}"#),
        ])],
    );
    let (sink, got) = kept();
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream");
    stream.feed(&chunk(1));
    until("the words", || updates(&got).len() == 2);
    drop(stream);
    until("closed", || {
        stub.live().first().is_some_and(|live| live.closed)
    });
    // No `input_audio_buffer.end`: the rest isn't confirmed.
    assert_eq!(stub.live()[0].texts, Vec::<String>::new());
    assert_eq!(updates(&got), vec![final_("Das ist"), partial(" ein")]);
}

/// More audio waits for a slow server than the connection holds: with the
/// stream dropped, what hasn't gone out by then never does.
#[test]
fn a_dropped_stream_sends_nothing_of_what_still_waits() {
    let stub = Stub::start();
    let client = client_of(&stub, MODELS, vec![Answer::live(&[])]);
    let (sink, _) = kept();
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream");
    stub.read_slowly(Duration::from_secs(1));
    let piece = vec![0.1; 100_000];
    let fed = 100 * 2 * piece.len();
    for _ in 0..100 {
        stream.feed(&piece);
    }
    until("some of it there", || {
        stub.live()
            .first()
            .is_some_and(|live| !live.audio.is_empty())
    });
    drop(stream);
    stub.read_slowly(Duration::ZERO);
    until("over", || stub.live()[0].over);
    let got = stub.live()[0].audio.len();
    println!("{got} of {fed} bytes went out before the drop");
    assert!(got < fed, "all of it went out after the drop");
}

#[test]
fn no_stream_begins_where_the_server_shows_no_live_words() {
    let stub = Stub::start();
    let without_nemotron = r#"{"object":"list","data":[{"id":"parakeet-ultra","object":"model"}]}"#;
    let client = client_of(&stub, without_nemotron, vec![Answer::live(&[])]);
    let (sink, _) = kept();
    assert!(client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .is_none());

    let stub = Stub::start();
    let client = client_of(&stub, MODELS, vec![Answer::live(&[])]);
    // Parakeet writes text, it shows no words.
    let (sink, _) = kept();
    assert!(client
        .streams("parakeet-ultra")
        .begin_stream(&german(), sink)
        .is_none());
    // A server that is no longer set.
    client.set_target(None);
    let (sink, _) = kept();
    assert!(client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .is_none());
    assert!(!client.streams(PREVIEW).load(std::path::Path::new("/m")));
    assert!(stub.seen_at(LIVE).is_empty());
}

#[test]
fn the_engine_needs_a_server_set_and_holds_no_model_here() {
    let stub = Stub::start();
    let client = client_of(&stub, MODELS, vec![Answer::live(&[])]);
    let streams = client.streams(PREVIEW);
    assert!(streams.load(std::path::Path::new("/models/nemotron.gguf")));
    assert_eq!(
        streams.rewarm(),
        danywhere_core::speech_engine::Rewarm::NotLoaded
    );
    assert!(!streams.failing());
}

/// Against a real Sharplight server, by hand (see
/// `tools/sharplight-test-server/run_client_check.sh live` in the sidecar):
/// `DANYWHERE_SHARPLIGHT_TEST_BASE`, `DANYWHERE_SHARPLIGHT_TEST_KEY` and
/// `DANYWHERE_SHARPLIGHT_TEST_WAV` (16 kHz mono, 16 bit). Streams the WAV in
/// real time, then opens a second stream while the first holds the server's
/// one live place.
#[test]
#[ignore = "needs a Sharplight server, its key and a recording"]
fn live_against_a_real_server() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let client = SharplightClient::start_polling_every(Duration::from_secs(5));
    client.set_target(SharplightTarget::from_settings(
        &var("DANYWHERE_SHARPLIGHT_TEST_BASE"),
        &var("DANYWHERE_SHARPLIGHT_TEST_KEY"),
    ));
    let end = Instant::now() + Duration::from_secs(10);
    while !matches!(client.state(), LinkState::Connected(_)) {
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

    let streams = client.streams(PREVIEW);
    for round in 1..=2 {
        let begun = Instant::now();
        let timed: Arc<Mutex<Vec<(Duration, StreamUpdate)>>> = Arc::default();
        let sink = {
            let timed = Arc::clone(&timed);
            Box::new(move |update: StreamUpdate| {
                timed.lock().unwrap().push((begun.elapsed(), update));
            })
        };
        let mut stream = streams.begin_stream(&german(), sink).expect("a stream");
        let mut second = None;
        for (index, piece) in pcm.chunks(1600).enumerate() {
            stream.feed(piece);
            if round == 2 && index == 10 {
                // A second recording while the first holds the place.
                let seen: Kept = Arc::default();
                let sink = {
                    let seen = Arc::clone(&seen);
                    Box::new(move |update: StreamUpdate| seen.lock().unwrap().push(update))
                };
                let mut other = streams.begin_stream(&german(), sink).expect("a stream");
                other.feed(piece);
                second = Some((other, seen, Instant::now()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // The rest of the last partial needs a moment of the server's.
        std::thread::sleep(Duration::from_millis(1500));
        let timed = timed.lock().unwrap().clone();
        println!(
            "round {round}: {:.1} s of audio, {} updates, first after {:?}",
            pcm.len() as f32 / 16_000.0,
            timed.len(),
            timed.first().map(|(at, _)| *at)
        );
        for (at, update) in &timed {
            println!("  {:>6} ms {update:?}", at.as_millis());
        }
        assert!(
            timed.iter().any(
                |(_, update)| matches!(update, StreamUpdate::Final(text) if !text.trim().is_empty())
            ),
            "no confirmed words"
        );
        if let Some((other, seen, opened)) = second {
            println!(
                "second stream: {} updates in {:?} (its place was taken)",
                seen.lock().unwrap().len(),
                opened.elapsed()
            );
            drop(other);
        }
        drop(stream);
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// A sign-in that hands out `slt_live`, or no token at all.
struct LiveSignIn {
    fault: Option<crate::sharplight_client::BearerFault>,
}

impl crate::sharplight_client::BearerSource for LiveSignIn {
    fn identity(&self) -> String {
        "google:sub-live".to_string()
    }

    fn bearer(&self) -> crate::sharplight_client::BearerFuture<'_> {
        Box::pin(async move {
            match self.fault {
                Some(fault) => Err(fault),
                None => Ok("slt_live".to_string()),
            }
        })
    }

    /// No renewal of its own: the next token it gives.
    fn renew_refused(&self, _token: &str) -> crate::sharplight_client::BearerFuture<'_> {
        self.bearer()
    }
}

#[test]
fn a_signed_in_stream_opens_with_a_token_of_the_sign_in() {
    let stub = Stub::start();
    let client = client_of(
        &stub,
        MODELS,
        vec![Answer::live(&[(
            0,
            r#"{"type":"session.created","session":{"language":"de"}}"#,
        )])],
    );
    client.set_target(SharplightTarget::signed_in(
        &stub.base(),
        Arc::new(LiveSignIn { fault: None }),
    ));
    // Connected with the sign-in, not still with the key: the model list
    // was asked with its token since.
    until("connected with the sign-in", || {
        matches!(client.state(), LinkState::Connected(_))
            && stub.seen_at("/v1/models").last().is_some_and(|asked| {
                asked.headers.get("authorization").map(String::as_str) == Some("Bearer slt_live")
            })
    });
    let (sink, _got) = kept();
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(&german(), sink)
        .expect("a stream");
    stream.feed(&chunk(1));
    until("asked", || stub.seen_at(LIVE).len() == 1);
    assert_eq!(
        stub.seen_at(LIVE)[0]
            .headers
            .get("authorization")
            .map(String::as_str),
        Some("Bearer slt_live")
    );
}

//! DanyWhere: what a Sharplight server gets of a hold shortcut alone whose
//! key goes up before the hold time: nothing, no audio and no request.
//!
//! A hold shortcut alone starts a visible dictation at its press (overlay,
//! start sound, microphone), and a release before the hold time discards
//! it. Its live preview's stream holds back what would go to a server
//! until the press is a dictation (`TranscriptionManager::
//! hold_back_server_audio`): held past the hold time, it goes out from the
//! press on, every frame in order; released sooner, it is dropped and the
//! WebSocket is never asked for. These tests play the recorder's frames
//! (32 ms each from the press on, a microphone open at once, the worst
//! case) through the manager's router and the link's real code against the
//! stub server: first as the app's start and discard do it, then with the
//! press and the release handed to the coordinator.

use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::speech_engine::SpeechEngine;
use danywhere_core::speech_server::ServerLink;
use danywhere_core::transcription_coordinator::DecidedBy;

use super::stub::{Answer, Stub};
use super::tests::{until, KEY, MODELS};
use super::{SharplightClient, SharplightTarget};
use crate::server_client::LinkState;
use crate::transcription::press_testing::{
    manager_previewed_in, press_too_short, Coordinated, Previewed, FRAME, HOLD_TIME, SOON, TABLE,
    TOO_SHORT, WAYS,
};

/// The live preview's model on the server.
const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
const LIVE: &str = "/v1/audio/transcriptions";
/// Bytes of 16-bit audio per millisecond at 16 kHz.
const BYTES_PER_MS: usize = 32;
/// The server's first words, as soon as a byte of audio is there.
const FIRST_WORDS: &str = r#"{"type":"transcript.partial","text":"Hallo"}"#;

/// A client of `stub` whose live words open after `handshake`, and a
/// manager whose preview runs there.
fn previewed_in(stub: &Stub, handshake: Duration) -> (SharplightClient, Previewed) {
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(
        LIVE,
        vec![Answer::live(&[(1, FIRST_WORDS)]).after(handshake)],
    );
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || {
        matches!(client.state(), LinkState::Connected(_))
    });
    assert!(
        danywhere_core::speech_server::offers_live(&client, PREVIEW),
        "the server shows live words"
    );
    // A minute for the handshake: a machine that stalls longer than the
    // app's three seconds shows its words all the same.
    let previewed = manager_previewed_in(
        Arc::new(client.streams_within(PREVIEW, Duration::from_secs(60))) as Arc<dyn SpeechEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
        RecordingPreview::default(),
    );
    (client, previewed)
}

/// The milliseconds of audio the stub's WebSockets got, and whether one
/// was asked for at all.
fn at_the_server(stub: &Stub) -> (usize, bool) {
    let asked = !stub.seen_at(LIVE).is_empty() || !stub.live().is_empty();
    let got: usize = stub.live().iter().map(|live| live.audio.len()).sum();
    (got / BYTES_PER_MS, asked)
}

/// A press released too soon with a server whose WebSocket opens after
/// `handshake`: nothing reaches it.
fn a_short_press_with_handshake(handshake: Duration) {
    let stub = Stub::start();
    let (_client, previewed) = previewed_in(&stub, handshake);
    let recorded = press_too_short(&previewed.manager);
    // Whatever would still be on its way arrives meanwhile.
    std::thread::sleep(handshake + Duration::from_millis(500));
    let (got, asked) = at_the_server(&stub);
    eprintln!(
        "Sharplight preview, handshake {} ms: {got} ms of {recorded} ms recorded reached the \
         server, WebSocket asked for: {asked}",
        handshake.as_millis()
    );
    assert_eq!(got, 0, "no audio reaches the server");
    assert!(!asked, "not even the WebSocket is asked for");
}

#[test]
fn a_short_press_sends_nothing_to_a_sharplight_preview_over_a_fast_line() {
    a_short_press_with_handshake(Duration::ZERO);
}

#[test]
fn a_short_press_sends_nothing_to_a_sharplight_preview_whose_websocket_would_open_during_it() {
    a_short_press_with_handshake(Duration::from_millis(150));
}

#[test]
fn a_short_press_sends_nothing_to_a_sharplight_preview_whose_websocket_would_open_after_it() {
    a_short_press_with_handshake(Duration::from_millis(600));
}

/// The samples the stub's WebSocket got, as frames: each frame's value
/// (the frames of `press_testing::frame` differ) and how many samples it
/// had in a row.
fn frames_at_the_server(stub: &Stub) -> Vec<(i16, usize)> {
    let mut frames: Vec<(i16, usize)> = Vec::new();
    for live in stub.live() {
        for pair in live.audio.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes(*pair);
            match frames.last_mut() {
                Some((value, count)) if *value == sample => *count += 1,
                _ => frames.push((sample, 1)),
            }
        }
    }
    frames
}

/// The key goes down and up in the coordinator, too soon: the server sees
/// nothing of it.
#[test]
fn a_short_press_handed_to_the_coordinator_reaches_no_sharplight_server() {
    let stub = Stub::start();
    let (_client, previewed) = previewed_in(&stub, Duration::ZERO);
    let keys = Coordinated::over(&previewed.manager);
    let pressed = keys.press();
    keys.release(pressed, TOO_SHORT);
    keys.until("the discard", |did| did.discarded == 1);
    std::thread::sleep(Duration::from_millis(500));
    let (got, asked) = at_the_server(&stub);
    let did = keys.did.lock().unwrap();
    eprintln!(
        "Sharplight, through the coordinator, released at {} ms: {got} ms of {} ms recorded \
         reached the server, WebSocket asked for: {asked}",
        TOO_SHORT.as_millis(),
        did.frames as usize * FRAME / 16
    );
    assert!(did.frames > 0, "the microphone recorded meanwhile");
    assert!(did.let_go_at.is_none(), "nothing was let go");
    assert_eq!(got, 0);
    assert!(!asked);
}

/// Held past the hold time: the server gets the same audio as before the
/// hold time held anything back, every frame from the press on, in order,
/// without a gap where the held-back frames meet the ones that follow.
#[test]
fn a_press_held_past_the_hold_time_reaches_a_sharplight_server_whole_from_the_press_on() {
    for handshake in [Duration::ZERO, Duration::from_millis(150)] {
        let stub = Stub::start();
        let (_client, previewed) = previewed_in(&stub, handshake);
        let keys = Coordinated::over(&previewed.manager);
        let pressed = keys.press();
        keys.release_once_let_go(pressed);
        keys.until("the stop", |did| did.stopped == 1);
        let frames = keys.did.lock().unwrap().frames as usize;
        until("every frame at the server", || {
            frames_at_the_server(&stub).len() >= frames
        });
        let got = frames_at_the_server(&stub);
        previewed.manager.cancel_stream();
        assert_eq!(got.len(), frames, "every frame, none twice");
        for (k, (value, count)) in got.iter().enumerate() {
            assert_eq!(*count, FRAME, "frame {} whole", k + 1);
            if k > 0 {
                assert!(*value > got[k - 1].0, "frame {} after frame {k}", k + 1);
            }
        }
        // The first frame is the press's first.
        assert_eq!(got[0].0, i16::from_le_bytes(first_frame_sample()));
        let let_go = keys.did.lock().unwrap().let_go_at.expect("let go");
        let after = let_go.duration_since(pressed);
        eprintln!(
            "Sharplight, handshake {} ms, held 1000 ms: {frames} frames of {frames} at the \
             server in order, let go {} ms after the press",
            handshake.as_millis(),
            after.as_millis()
        );
        assert!(after >= HOLD_TIME, "not before the hold time");
    }
}

/// The first frame's sample as the stub got it: the link's conversion of
/// [`press_testing::frame`]`(1)`, read back from a stream fed nothing else.
fn first_frame_sample() -> [u8; 2] {
    let stub = Stub::start();
    let (client, _previewed) = previewed_in(&stub, Duration::ZERO);
    let mut stream = client
        .streams(PREVIEW)
        .begin_stream(
            &danywhere_core::speech_engine::StreamRequest {
                language: Some("de".to_string()),
            },
            Box::new(|_| {}),
        )
        .expect("a stream");
    stream.feed(&crate::transcription::press_testing::frame(1));
    until("the frame", || {
        stub.live()
            .iter()
            .map(|live| live.audio.len())
            .sum::<usize>()
            >= 2 * FRAME
    });
    let audio = &stub.live()[0].audio;
    [audio[0], audio[1]]
}

/// How much later the preview's first words come, before and after the
/// hold time held back the audio, by the time the server's WebSocket
/// takes to open. The times are printed as a table and not checked, since
/// a busy machine is as late as it likes. The order is: with the key down,
/// the server is handed nothing before the hold time, and after it the
/// words come by themselves, before the key goes up and never sooner than
/// the hold time and the handshake after it.
#[test]
fn the_preview_s_first_words_come_after_the_hold_time_and_the_handshake() {
    let mut rows = Vec::new();
    for handshake in [0, 150, 600].map(Duration::from_millis) {
        let before = {
            let stub = Stub::start();
            let (_client, previewed) = previewed_in(&stub, handshake);
            let pressed = Instant::now();
            previewed.manager.hold_back_server_audio(false);
            previewed
                .manager
                .start_stream(crate::transcription::press_testing::previewed());
            let recorder =
                crate::transcription::press_testing::Recorder::start(&previewed.manager, pressed);
            let words = previewed.first_words();
            recorder.stop();
            previewed.manager.cancel_stream();
            words.expect("words").duration_since(pressed)
        };
        let after = {
            let stub = Stub::start();
            let (_client, previewed) = previewed_in(&stub, handshake);
            let keys = Coordinated::over(&previewed.manager);
            let pressed = keys.press();
            keys.hands_nothing_before_the_hold_time(pressed, || at_the_server(&stub) != (0, false));
            let words = previewed.first_words();
            keys.release(pressed, Duration::from_millis(1500));
            keys.until("the stop", |did| did.stopped == 1);
            previewed.manager.cancel_stream();
            words.expect("words").duration_since(pressed)
        };
        rows.push((handshake, before, after));
    }
    eprintln!("| Sharplight handshake | first words before | after | later by |");
    eprintln!("|---|---|---|---|");
    for (handshake, before, after) in &rows {
        eprintln!(
            "| {} ms | {} ms | {} ms | {} ms |",
            handshake.as_millis(),
            before.as_millis(),
            after.as_millis(),
            after.as_millis() as i128 - before.as_millis() as i128
        );
    }
    for (handshake, _, after) in rows {
        assert!(
            after >= HOLD_TIME + handshake,
            "no words before the hold time"
        );
    }
}

/// What a dictation's end waits for its preview in a server that refuses
/// the WebSocket or never answers its handshake, as the first dictation
/// after the app's start (a fresh link), before and after the audio was
/// held back: nothing, in either case. The handshake has a minute here and
/// no answer comes in ten, so an end that waited for the preview would
/// take far longer than [`SOON`], and one that doesn't stays far below it
/// on a busy machine too; the times are printed as a table.
#[test]
fn a_dictation_s_end_loses_no_time_to_a_sharplight_preview_that_refuses_or_never_answers() {
    let held = Duration::from_millis(1000);
    let mut rows = Vec::new();
    for (server, answer) in [
        ("refuses (503)", Answer::json(503, "{}")),
        (
            "never answers",
            Answer::live(&[]).after(Duration::from_secs(600)),
        ),
    ] {
        let mut ends = Vec::new();
        for held_back in [false, true] {
            let stub = Stub::start();
            stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
            stub.answer(LIVE, vec![answer.clone()]);
            let client = SharplightClient::start_polling_every(Duration::from_millis(50));
            client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
            until("connected", || {
                matches!(client.state(), LinkState::Connected(_))
            });
            let previewed = manager_previewed_in(
                Arc::new(client.streams_within(PREVIEW, Duration::from_secs(60)))
                    as Arc<dyn SpeechEngine>,
                Arc::new(client.clone()) as Arc<dyn ServerLink>,
                RecordingPreview::default(),
            );
            ends.push(crate::transcription::press_testing::dictation_end_after(
                &previewed.manager,
                held_back,
                held,
            ));
        }
        rows.push((server, ends[0], ends[1]));
    }
    eprintln!("| Sharplight preview | dictation's end before | now |");
    eprintln!("|---|---|---|");
    for (server, before, now) in &rows {
        eprintln!(
            "| {server} | {} ms | {} ms |",
            before.as_millis(),
            now.as_millis()
        );
    }
    for (server, before, now) in rows {
        assert!(before < SOON && now < SOON, "{server}: {now:?}, {before:?}");
    }
}

/// Cut to its instruction around the hold time, by either of the two that
/// decide: the text and the instruction are written whole, each from its own
/// audio, and the server's preview got nothing of what a key dropped and
/// nothing of the instruction.
#[test]
fn a_cut_around_the_hold_time_loses_nothing_and_sends_sharplight_nothing_dropped() {
    for who in [DecidedBy::Coordinator, DecidedBy::Rules] {
        eprintln!("Sharplight, decided by {who:?}\n{TABLE}");
        for way in WAYS {
            let stub = Stub::start();
            let (_client, previewed) = previewed_in(&stub, Duration::ZERO);
            let did = way.play(who, &previewed.manager);
            // Whatever would still be on its way arrives meanwhile.
            std::thread::sleep(Duration::from_millis(500));
            let got = frames_at_the_server(&stub);
            for (k, (value, count)) in got.iter().enumerate() {
                assert_eq!(*count, FRAME, "{}: frame {} whole", way.name, k + 1);
                assert!(k == 0 || *value > got[k - 1].0, "{}: in order", way.name);
            }
            let runs: Vec<usize> = previewed.runs.runs().iter().map(|run| run.0).collect();
            eprintln!("{}", way.line(&did, &runs, got.len()));
            way.holds(&did, &runs, got.len());
        }
    }
}

//! DanyWhere: a silent press of a hold shortcut alone, released before its
//! hold time, while the start sound plays: what reaches a Sharplight server
//! that shows the live preview, before and after the press held its audio
//! back (A245).
//!
//! The start sound is on out of the box, and so is the voice activity
//! detector, which passes the recorder's frames to the live preview only
//! where it hears a voice, with its prefill before. The sound reaches the
//! microphone some 230 ms after the recording's first audio
//! (`own_sound::scenes::SOUND_AT`, measured 211 to 246 ms), inside a press
//! released at 290 ms and its grace. These tests play the bundled start
//! sound (`marimba_e4.wav`, as the start sound tests of `own_sound` do) at
//! several levels over a quiet room into the fake microphone, through the
//! real recorder and its detector, to the manager's router, at a
//! recording's pace; the recorder and the stream are dropped as a discard
//! drops them.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_audio::audio_toolkit::decode_audio_file;
use danywhere_audio::recorder::fake_microphone::{self, FakeMic};
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_start::Microphone;
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::speech_engine::SpeechEngine;
use danywhere_core::speech_server::ServerLink;

use super::stub::{Answer, Stub};
use super::tests::{until, KEY, MODELS};
use super::{SharplightClient, SharplightTarget};
use crate::server_client::LinkState;
use crate::transcription::press_testing::{
    manager_previewed_in, previewed, Previewed, GRACE, HOLD_KEY, TOO_SHORT,
};

const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
const LIVE: &str = "/v1/audio/transcriptions";
const RATE: usize = 16_000;
/// Where the start sound arrives after the recording's first audio.
const SOUND_AT: usize = 230 * RATE / 1000;

/// The bundled start sound at 16 kHz.
fn start_sound() -> Vec<f32> {
    decode_audio_file(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../resources")
            .join("marimba_e4.wav"),
    )
    .expect("the bundled sound")
}

/// The level of the loudest 16 ms of `samples`, in dBFS.
fn loudest_db(samples: &[f32]) -> f32 {
    samples
        .chunks(256)
        .map(|frame| {
            let energy = frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32;
            10.0 * energy.max(1e-12).log10()
        })
        .fold(f32::MIN, f32::max)
}

/// What the microphone hears of a silent press of `ms`: a quiet room
/// (noise about −70 dBFS) and the start sound from `SOUND_AT` on, its
/// loudest 16 ms at `level` dBFS.
fn silent_press_with_sound(level: f32, ms: usize) -> Vec<f32> {
    let len = ms * RATE / 1000;
    let mut state: u32 = 0x1357_9bdf;
    let deviation = 10f32.powf(-70.0 / 20.0);
    let mut heard: Vec<f32> = (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * deviation * 12f32.sqrt()
        })
        .collect();
    let sound = start_sound();
    let gain = 10f32.powf((level - loudest_db(&sound)) / 20.0);
    for (slot, sample) in heard[SOUND_AT..].iter_mut().zip(sound.iter()) {
        *slot += sample * gain;
    }
    heard
}

/// A client of `stub` that shows live words, and a manager whose preview
/// runs there.
fn previewed_in(stub: &Stub) -> (SharplightClient, Previewed) {
    stub.answer("/v1/models", vec![Answer::json(200, MODELS)]);
    stub.answer(LIVE, vec![Answer::live(&[])]);
    let client = SharplightClient::start_polling_every(Duration::from_millis(50));
    client.set_target(SharplightTarget::from_settings(&stub.base(), KEY));
    until("connected", || {
        matches!(client.state(), LinkState::Connected(_))
    });
    let previewed = manager_previewed_in(
        Arc::new(client.streams(PREVIEW)) as Arc<dyn SpeechEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
        RecordingPreview::default(),
    );
    (client, previewed)
}

/// What one silent press with the start sound at `level` handed on: the
/// milliseconds the detector passed to the router, those that reached the
/// server, and whether the server's WebSocket was asked for.
fn a_silent_press(level: f32, held_back: bool) -> (usize, usize, bool) {
    let stub = Stub::start();
    let (_client, bench) = previewed_in(&stub);
    let manager = &bench.manager;
    let mic: FakeMic = fake_microphone::mic();
    let passed = Arc::new(AtomicUsize::new(0));
    let recorder = {
        let router = manager.stream_router();
        let passed = Arc::clone(&passed);
        AudioRecordingManager::with_host(
            fake_microphone::host(&mic, fake_microphone::settings()),
            Arc::new(move |frame: &[f32]| {
                use danywhere_core::audio_stream::LiveFrames;
                passed.fetch_add(frame.len(), Ordering::SeqCst);
                router.feed(frame);
            }),
        )
        .expect("a recorder over the fake microphone")
    };
    // The start as the app's: the stream, then the microphone, with the
    // detector out of the box.
    manager.hold_back_server_audio(held_back);
    manager.start_stream(previewed());
    recorder
        .try_start(HOLD_KEY, VadPolicy::Offline, None)
        .expect("the microphone records");
    // The press and its grace at a recording's pace, 10 ms a block.
    let began = Instant::now();
    let heard = silent_press_with_sound(level, (TOO_SHORT + GRACE).as_millis() as usize);
    for (k, block) in heard.chunks(160).enumerate() {
        let due = began + Duration::from_millis(10 * k as u64);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        assert!(mic.push(block), "the fake microphone is streaming");
    }
    // The discard: the recorder first, then the stream
    // (`app_ports::cancel::clean_up`).
    let stopped = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stopped.load(Ordering::Acquire) {
                mic.push(&[]);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        recorder.cancel_recording();
        stopped.store(true, Ordering::Release);
    });
    manager.cancel_stream();
    std::thread::sleep(Duration::from_millis(500));
    let got: usize = stub.live().iter().map(|live| live.audio.len()).sum();
    let asked = !stub.seen_at(LIVE).is_empty() || !stub.live().is_empty();
    (passed.load(Ordering::SeqCst) * 1000 / RATE, got / 32, asked)
}

/// Before the audio was held back, a silent press sent the server what
/// the detector passed of the start sound and its prefill; now nothing
/// goes, at any level, and no WebSocket is asked for.
#[test]
fn a_silent_press_with_the_start_sound_sends_nothing_at_any_level() {
    let mut rows = Vec::new();
    for level in [-50.0, -45.0, -40.0, -30.0, -20.0, -10.0] {
        let before = a_silent_press(level, false);
        let after = a_silent_press(level, true);
        rows.push((level, before, after));
    }
    eprintln!(
        "| start sound, loudest 16 ms | detector passed | at the server before | WebSocket \
         before | at the server now | WebSocket now |"
    );
    eprintln!("|---|---|---|---|---|---|");
    for (level, before, after) in &rows {
        eprintln!(
            "| {level} dBFS | {} ms | {} ms | {} | {} ms | {} |",
            before.0,
            before.1,
            if before.2 { "asked" } else { "no" },
            after.1,
            if after.2 { "asked" } else { "no" }
        );
    }
    for (level, _before, (_, got, asked)) in rows {
        assert_eq!(got, 0, "{level} dBFS: no audio reaches the server");
        assert!(!asked, "{level} dBFS: no WebSocket is asked for");
    }
}

//! DanyWhere: what a DanyWhere server gets of a hold shortcut alone whose
//! key goes up before the hold time: nothing, no audio and no message on
//! the session that is open.
//!
//! A hold shortcut alone starts a visible dictation at its press, and a
//! release before the hold time discards it. The session with a DanyWhere
//! server is open before any dictation, so whatever the live preview's
//! stream is handed would go out at once; the stream holds it back until
//! the press is a dictation (`TranscriptionManager::
//! hold_back_server_audio`). These tests play the recorder's frames (32 ms
//! each from the press on) through the manager's router and the link's
//! real code against the test's server, which counts what it is handed:
//! as the app's start and discard do it, and with the press and the
//! release handed to the coordinator.

use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::server_protocol::{ClientMessage, PostProcessOffer, ServerMessage, UpdateKind};
use danywhere_core::speech_engine::SpeechEngine;
use danywhere_core::speech_server::ServerLink;
use danywhere_core::transcription_coordinator::DecidedBy;

use super::fake::{by_hand, connected, hello, Guest, Said, PREVIEW, WAIT};
use super::{LinkState, ServerClient};
use crate::transcription::press_testing::{
    manager_previewed_in, press_too_short, Coordinated, Previewed, Recorder, FRAME, HOLD_TIME,
    SOON, TABLE, TOO_SHORT, WAYS,
};

/// A manager whose preview runs in the server of `client`.
fn previewed_in(client: &ServerClient) -> Previewed {
    manager_previewed_in(
        Arc::new(client.streams(PREVIEW)) as Arc<dyn SpeechEngine>,
        Arc::new(client.clone()) as Arc<dyn ServerLink>,
        RecordingPreview::default(),
    )
}

/// Everything the server was told by now and within `quiet` after,
/// its signs of life left out.
async fn told_within(guest: &mut Guest, quiet: Duration) -> Vec<Said> {
    let mut told = Vec::new();
    while let Ok(said) = tokio::time::timeout(quiet, guest.next()).await {
        told.push(said);
    }
    told
}

/// Milliseconds of audio in `told`.
fn audio_ms(told: &[Said]) -> usize {
    told.iter()
        .map(|said| match said {
            Said::Audio(_, samples) => *samples,
            _ => 0,
        })
        .sum::<usize>()
        / 16
}

/// The session is open and the line fast: the server is told nothing of
/// the press, no stream and no audio.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_short_press_tells_a_danywhere_server_whose_session_is_open_nothing() {
    let (client, _dial, _arrivals, mut guest) = connected().await;
    let previewed = previewed_in(&client);
    let recorded = tokio::task::spawn_blocking(move || press_too_short(&previewed.manager))
        .await
        .unwrap();
    let told = told_within(&mut guest, Duration::from_millis(500)).await;
    eprintln!(
        "DanyWhere server, session open: {} ms of {recorded} ms recorded reached the server, \
         {} messages on the session",
        audio_ms(&told),
        told.len()
    );
    assert!(told.is_empty(), "the server was told {told:?}");
}

/// A line slower than the audio: nothing waits in its queue either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_short_press_tells_a_danywhere_server_over_a_slow_line_nothing() {
    let (client, dial, _arrivals, mut guest) = connected().await;
    // 2 KB every 250 ms: a quarter of what 16-bit audio at 16 kHz needs.
    dial.line().slow(2048, Duration::from_millis(250));
    let previewed = previewed_in(&client);
    let recorded = tokio::task::spawn_blocking(move || press_too_short(&previewed.manager))
        .await
        .unwrap();
    let told = told_within(&mut guest, Duration::from_secs(2)).await;
    eprintln!(
        "DanyWhere server, slow line: {} ms of {recorded} ms recorded reached the server, \
         {} messages on the session",
        audio_ms(&told),
        told.len()
    );
    assert!(told.is_empty(), "the server was told {told:?}");
}

/// The key goes down and up in the coordinator, too soon: the server is
/// told nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_short_press_handed_to_the_coordinator_tells_a_danywhere_server_nothing() {
    let (client, _dial, _arrivals, mut guest) = connected().await;
    let previewed = previewed_in(&client);
    let (frames, let_go) = tokio::task::spawn_blocking(move || {
        let keys = Coordinated::over(&previewed.manager);
        let pressed = keys.press();
        keys.release(pressed, TOO_SHORT);
        keys.until("the discard", |did| did.discarded == 1);
        let did = keys.did.lock().unwrap();
        (did.frames, did.let_go_at)
    })
    .await
    .unwrap();
    let told = told_within(&mut guest, Duration::from_millis(500)).await;
    eprintln!(
        "DanyWhere server, through the coordinator, released at {} ms: {} ms of {} ms recorded \
         reached the server",
        TOO_SHORT.as_millis(),
        audio_ms(&told),
        frames as usize * FRAME / 16
    );
    assert!(frames > 0, "the microphone recorded meanwhile");
    assert!(let_go.is_none());
    assert!(told.is_empty(), "the server was told {told:?}");
}

/// Held past the hold time: the stream begins, and the server gets every
/// frame from the press on, as many as before anything was held back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_press_held_past_the_hold_time_reaches_a_danywhere_server_whole() {
    let (client, _dial, _arrivals, mut guest) = connected().await;
    let previewed = previewed_in(&client);
    let (frames, after, previewed) = tokio::task::spawn_blocking(move || {
        let keys = Coordinated::over(&previewed.manager);
        let pressed = keys.press();
        keys.release_once_let_go(pressed);
        keys.until("the stop", |did| did.stopped == 1);
        let did = keys.did.lock().unwrap();
        let after = did.let_go_at.expect("let go").duration_since(pressed);
        (did.frames, after, previewed)
    })
    .await
    .unwrap();
    let mut told = Vec::new();
    while audio_ms(&told) < frames as usize * FRAME / 16 {
        told.push(
            tokio::time::timeout(WAIT, guest.next())
                .await
                .expect("the audio in time"),
        );
    }
    assert!(
        matches!(told[0], Said::Text(ClientMessage::StreamBegin { .. })),
        "the stream begins first"
    );
    let pieces: Vec<usize> = told
        .iter()
        .filter_map(|said| match said {
            Said::Audio(_, samples) => Some(*samples),
            _ => None,
        })
        .collect();
    eprintln!(
        "DanyWhere server, held 1000 ms: {} ms of {} ms recorded, let go {} ms after the press",
        audio_ms(&told),
        frames as usize * FRAME / 16,
        after.as_millis()
    );
    assert_eq!(pieces, vec![FRAME; frames as usize], "frame by frame");
    assert!(after >= HOLD_TIME);
    previewed.manager.cancel_stream();
}

/// The server's side for a measure of the first words: once the stream's
/// first audio is there, its first words.
async fn answers_the_first_audio(mut guest: Guest) -> Guest {
    let mut id = None;
    loop {
        match tokio::time::timeout(WAIT, guest.next())
            .await
            .expect("told")
        {
            Said::Text(ClientMessage::StreamBegin { id: begun, .. }) => id = Some(begun),
            Said::Audio(..) => {
                let id = id.expect("the stream began first");
                guest.say(ServerMessage::StreamBegun { id, preview: true });
                guest.say(ServerMessage::StreamUpdate {
                    id,
                    kind: UpdateKind::Partial,
                    text: "Hallo".to_string(),
                    received_s: 0.03,
                });
                return guest;
            }
            _ => {}
        }
    }
}

/// How much later the preview's first words come from a DanyWhere server
/// now that the audio waits for the hold time. The times are printed as a
/// table and not checked; the order is: nothing is let go before the hold
/// time, and after it the words come by themselves, while the key is down.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_preview_s_first_words_from_a_danywhere_server_come_after_the_hold_time() {
    let (client, _dial, _arrivals, guest) = connected().await;
    // Before: the stream begins at the press, as without holding back.
    let previewed = previewed_in(&client);
    let answering = tokio::spawn(answers_the_first_audio(guest));
    let (before, previewed) = tokio::task::spawn_blocking(move || {
        let pressed = Instant::now();
        previewed.manager.hold_back_server_audio(false);
        previewed
            .manager
            .start_stream(crate::transcription::press_testing::previewed());
        let recorder = Recorder::start(&previewed.manager, pressed);
        let words = previewed.first_words();
        recorder.stop();
        previewed.manager.cancel_stream();
        (words.expect("words").duration_since(pressed), previewed)
    })
    .await
    .unwrap();
    let mut guest = answering.await.unwrap();
    let _ = told_within(&mut guest, Duration::from_millis(300)).await;
    // After: the coordinator lets the audio go at the hold time.
    let answering = tokio::spawn(answers_the_first_audio(guest));
    let after = tokio::task::spawn_blocking(move || {
        let keys = Coordinated::over(&previewed.manager);
        let pressed = keys.press();
        keys.hands_nothing_before_the_hold_time(pressed, || false);
        let words = previewed.first_words();
        keys.release(pressed, Duration::from_millis(1500));
        keys.until("the stop", |did| did.stopped == 1);
        previewed.manager.cancel_stream();
        words.expect("words").duration_since(pressed)
    })
    .await
    .unwrap();
    answering.await.unwrap();
    eprintln!("| DanyWhere server | first words before | after | later by |");
    eprintln!("|---|---|---|---|");
    eprintln!(
        "| session open | {} ms | {} ms | {} ms |",
        before.as_millis(),
        after.as_millis(),
        after.as_millis() as i128 - before.as_millis() as i128
    );
    assert!(after >= HOLD_TIME, "no words before the hold time");
}

/// What a dictation's end waits for its preview in a DanyWhere server that
/// hangs (reads and answers nothing) or whose connection is gone and
/// refused at the address, before and after the audio was held back:
/// nothing, in either case. The link of the one that hangs never gives it
/// up here, so an end that waited for its preview would never come, and
/// one that doesn't stays far below [`SOON`] on a busy machine too; the
/// times are printed as a table.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dictation_s_end_loses_no_time_to_a_danywhere_server_that_hangs_or_refuses() {
    let held = Duration::from_millis(1000);
    let mut rows = Vec::new();
    for server in ["hangs", "refuses"] {
        let mut ends = Vec::new();
        for held_back in [false, true] {
            // The link's other end, kept until the dictation is over.
            let (client, _other_end): (ServerClient, Box<dyn Any + Send>) = if server == "hangs" {
                // A link that stays connected and never says anything.
                let state = LinkState::Connected(hello(PostProcessOffer::default()));
                let (client, link) = by_hand(state);
                (client, Box::new(link))
            } else {
                let (client, dial, arrivals, mut guest) = connected().await;
                dial.line().unreachable(true);
                guest.close();
                (client, Box::new((dial, arrivals)))
            };
            let previewed = previewed_in(&client);
            let end = tokio::task::spawn_blocking(move || {
                crate::transcription::press_testing::dictation_end_after(
                    &previewed.manager,
                    held_back,
                    held,
                )
            })
            .await
            .unwrap();
            ends.push(end);
        }
        rows.push((server, ends[0], ends[1]));
    }
    eprintln!("| DanyWhere server | dictation's end before | now |");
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
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_around_the_hold_time_loses_nothing_and_sends_a_server_nothing_dropped() {
    for who in [DecidedBy::Coordinator, DecidedBy::Rules] {
        eprintln!("DanyWhere server, decided by {who:?}\n{TABLE}");
        for way in WAYS {
            let (client, _dial, _arrivals, mut guest) = connected().await;
            let previewed = previewed_in(&client);
            let (did, runs) = tokio::task::spawn_blocking(move || {
                let did = way.play(who, &previewed.manager);
                let runs = previewed.runs.runs();
                (did, runs.iter().map(|run| run.0).collect::<Vec<_>>())
            })
            .await
            .unwrap();
            let told = told_within(&mut guest, Duration::from_millis(500)).await;
            let frames = audio_ms(&told) * 16 / FRAME;
            eprintln!("{}", way.line(&did, &runs, frames));
            way.holds(&did, &runs, frames);
        }
    }
}

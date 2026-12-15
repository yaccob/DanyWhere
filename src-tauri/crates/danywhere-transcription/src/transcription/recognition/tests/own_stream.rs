//! DanyWhere: the own stream of a model the helper holds
//! (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`): it is loaded there
//! with its live path, reads as streaming, and a recording's stream runs in
//! the helper, shows its words and ends with the recording's text. Without a
//! text the recording is run as a whole.

use super::*;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::events::CoreEvent;
use danywhere_core::speech_engine::StreamUpdate;
use std::sync::mpsc;

use crate::transcription::live::FrameStep;

/// One frame as the recorder hands them out: 32 ms at 16 kHz.
const FRAME: [f32; 512] = [0.25; 512];

/// English dictations with the model whose id begins with `prefix`, held by
/// the helper.
fn held_by_the_helper(prefix: &str) -> (Setup, Fakes) {
    let mut settings = settings();
    settings.selected_model = id(prefix);
    settings.selected_language = "en".to_string();
    let (test, fakes) = setup_on(settings, None, Journal::default());
    test.manager.load_model(&id(prefix)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    (test, fakes)
}

/// The live texts sent to the frontend since the last look: confirmed,
/// tentative, and whether their source confirms while it records.
fn live_texts(events: Vec<CoreEvent>) -> Vec<(String, String, bool)> {
    events
        .into_iter()
        .filter_map(|event| match event {
            CoreEvent::StreamText {
                committed,
                tentative,
                confirms_while_recording,
            } => Some((committed, tentative, confirms_while_recording)),
            _ => None,
        })
        .collect()
}

/// Begins a recording's live decode with the stored settings and hands it
/// `frames` frames.
fn record(test: &Setup, frames: usize) {
    test.manager.start_stream(test.settings.clone());
    let router = test.manager.stream_router();
    for _ in 0..frames {
        router.feed(&FRAME);
    }
}

#[test]
fn a_model_whose_stream_runs_in_the_helper_loads_there_with_its_live_path_and_streams() {
    for prefix in [UNIFIED, NEMOTRON] {
        let (test, _fakes) = held_by_the_helper(prefix);
        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(prefix),
                cpu_only: false,
                live: true,
            }],
            "{prefix}"
        );
        let info = test.manager.loaded_info().expect("a model is loaded");
        assert!(info.capabilities.supports_streaming, "{prefix}");
    }
}

#[test]
fn a_model_that_does_not_stream_loads_in_the_helper_without_its_live_path() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert!(!test.runs.loads()[0].live);
    let info = test.manager.loaded_info().expect("a model is loaded");
    assert!(!info.capabilities.supports_streaming);
}

#[test]
fn a_model_a_server_holds_never_reads_as_streaming() {
    let mut settings = settings();
    settings.selected_model = id(UNIFIED);
    settings.selected_language = "en".to_string();
    let with = with_server_and(settings);
    with.link
        .connected(vec![offered("parakeet-unified-en-0.6b", false, true)]);
    with.test.manager.load_model(&id(UNIFIED)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    let info = with.test.manager.loaded_info().expect("a model is loaded");
    assert!(!info.capabilities.supports_streaming);
}

#[test]
fn a_recording_streams_in_the_helper_shows_its_words_and_its_end_is_the_text() {
    let (test, fakes) = held_by_the_helper(UNIFIED);
    let streams = test.runs.streams();
    streams.answer_finish(Some(" Heute prüfen wir"));
    record(&test, 3);
    assert!(
        wait_until(|| streams.samples() == 3 * FRAME.len()),
        "the stream in the helper hears the recording: {:?} begun, {} samples",
        streams.requests(),
        streams.samples()
    );
    assert_eq!(
        streams.requests(),
        vec![StreamRequest {
            language: Some("en".to_string())
        }],
        "in the dictation's language"
    );

    // Its words show confirmed, then tentative, from a source that confirms
    // at the end.
    fakes.events.take();
    assert!(streams.report(StreamUpdate::Final("Heute".to_string())));
    assert!(streams.report(StreamUpdate::Partial(" prüfen".to_string())));
    assert!(streams.report(StreamUpdate::Final(" prüfen".to_string())));
    assert_eq!(
        live_texts(fakes.events.take()),
        vec![
            ("Heute".to_string(), String::new(), false),
            ("Heute".to_string(), " prüfen".to_string(), false),
            ("Heute prüfen".to_string(), String::new(), false),
        ]
    );

    let text = test
        .manager
        .transcribe_recording(vec![0.25; 3 * FRAME.len()], &test.settings)
        .unwrap()
        .text;
    assert_eq!(text, "Heute prüfen wir");
    assert_eq!(streams.finishes().len(), 1, "the stream was ended once");
    assert!(test.runs.runs().is_empty(), "no run of the whole recording");
}

#[test]
fn a_stream_in_the_helper_without_a_text_leaves_the_recording_to_a_run_in_the_helper() {
    for answer in [None, Some("  ")] {
        let (test, _fakes) = held_by_the_helper(UNIFIED);
        test.runs.streams().answer_finish(answer);
        record(&test, 3);
        let text = test
            .manager
            .transcribe_recording(vec![0.25; 3 * FRAME.len()], &test.settings)
            .unwrap()
            .text;
        assert_eq!(text, RecordingRuns::TEXT, "{answer:?}");
        assert_eq!(test.runs.runs().len(), 1, "{answer:?}");
        assert_eq!(
            test.runs.runs()[0].0,
            3 * FRAME.len(),
            "the whole recording"
        );
    }
}

/// The recording whose stream hung was cancelled before its run: the next
/// one's isn't taken for hung.
#[test]
fn a_stream_that_hung_says_nothing_of_the_next_recording() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    test.manager.stream_hung("the helper took too long");
    test.runs.streams().answer_finish(None);
    record(&test, 3);

    let text = test
        .manager
        .transcribe_recording(vec![0.25; 3 * FRAME.len()], &test.settings)
        .unwrap()
        .text;

    assert_eq!(text, RecordingRuns::TEXT);
    assert_eq!(test.runs.loads().len(), 1, "{:?}", test.runs.loads());
}

#[test]
fn a_cancelled_recording_drops_its_stream_in_the_helper() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    let streams = test.runs.streams();
    record(&test, 2);
    assert!(
        wait_until(|| streams.requests().len() == 1),
        "the stream begins in the helper"
    );
    test.manager.cancel_stream();
    assert!(
        wait_until(|| streams.ended() == 1),
        "the stream was dropped"
    );
    assert!(streams.finishes().is_empty(), "and not ended with a text");
}

#[test]
fn a_file_streamed_in_the_helper_says_whose_stream_wrote_its_text() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    test.runs.streams().answer_finish(Some("Heute prüfen wir"));
    let streamed = test
        .manager
        .stream_file(&[0.25; 3 * 512], &test.settings, Duration::ZERO)
        .unwrap();
    assert_eq!(streamed.text, "Heute prüfen wir");
    assert_eq!(streamed.streamed_by, Some(Engine::Sharplight));
    assert_eq!(test.runs.streams().samples(), 3 * 512, "every sample went");
    assert!(test.runs.runs().is_empty());
}

#[test]
fn a_file_whose_stream_gives_no_text_says_that_no_stream_wrote_it() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    let streamed = test
        .manager
        .stream_file(&[0.25; 3 * 512], &test.settings, Duration::ZERO)
        .unwrap();
    assert_eq!(streamed.text, RecordingRuns::TEXT);
    assert_eq!(streamed.streamed_by, None);
    assert_eq!(streamed.first_text_after_audio, None, "no text showed");
    // A second file waits for the first one's live decode to end.
    test.runs.streams().answer_finish(Some("Heute"));
    let again = test
        .manager
        .stream_file(&[0.25; 512], &test.settings, Duration::ZERO)
        .unwrap();
    assert_eq!(again.text, "Heute");
    assert_eq!(again.streamed_by, Some(Engine::Sharplight));
}

/// The stream shows text of a frame before the file's thread has moved on
/// from that frame's hand-over: the frame counts. The test hands the frames over one by one
/// and holds the file's thread right after each hand-over until it has
/// reported what the stream shows by then, so no pace and no load decide
/// the order.
#[test]
fn a_file_streamed_in_the_helper_says_after_how_much_audio_its_first_text_showed() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    let streams = test.runs.streams().clone();
    streams.answer_finish(Some("Heute prüfen wir"));
    let manager = test.manager.clone();
    let settings = test.settings.clone();
    let (handed, after) = mpsc::channel();
    let (go_on, held) = mpsc::channel::<()>();
    let streaming = std::thread::spawn(move || {
        manager.stream_file_stepped(&[0.25; 6 * FRAME.len()], &settings, |step| {
            if let FrameStep::Handed(index) = step {
                handed.send(index).unwrap();
                held.recv().unwrap();
            }
        })
    });

    // What the stream shows once each frame is in: blank text shows
    // nothing, the first text comes with the third frame, and a later one
    // moves nothing.
    let shown = |index| match index {
        1 => Some(StreamUpdate::Partial("  ".to_string())),
        2 => Some(StreamUpdate::Partial(" Heute".to_string())),
        4 => Some(StreamUpdate::Final(" Heute prüfen".to_string())),
        _ => None,
    };
    for index in 0..6 {
        assert_eq!(after.recv_timeout(Duration::from_secs(2)), Ok(index));
        assert!(
            wait_until(|| streams.samples() == (index + 1) * FRAME.len()),
            "frame {index} reaches the stream"
        );
        if let Some(update) = shown(index) {
            assert!(streams.report(update), "frame {index}");
        }
        go_on.send(()).unwrap();
    }

    let streamed = streaming.join().unwrap().unwrap();
    assert_eq!(streamed.text, "Heute prüfen wir");
    assert_eq!(streamed.streamed_by, Some(Engine::Sharplight));
    // Three frames of 32 ms.
    assert_eq!(
        streamed.first_text_after_audio,
        Some(Duration::from_millis(96)),
        "the stream showed text while the file went"
    );
}

#[test]
fn parakeet_unified_is_loaded_at_its_own_update_interval() {
    // What the helper's process is sent for the load: Parakeet Unified's
    // streams there update every 1040 ms, Nemotron's at the helper's own.
    let interval = |prefix: &str| {
        let (test, _fakes) = held_by_the_helper(prefix);
        let loads = test.runs.loads();
        assert_eq!(loads.len(), 1, "{prefix}: {loads:?}");
        let payload: serde_json::Value =
            serde_json::from_slice(&crate::speech_host::run_load_payload(&loads[0])).unwrap();
        payload.get("update_ms").cloned()
    };
    assert_eq!(interval(UNIFIED), Some(serde_json::json!(1040)));
    assert_eq!(interval(NEMOTRON), None);
}

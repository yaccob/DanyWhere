//! DanyWhere: the own stream of a model the helper holds
//! (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`): it is loaded there
//! with its live path, reads as streaming, and a recording's stream runs in
//! the helper, shows its words as the worker's stream does and ends with
//! the recording's text. Without a text the recording is run as a whole, in
//! the helper as before. Nemotron 3.5 and Parakeet Unified go there by the
//! setting, each as a row of the rule's on Apple silicon, and on any
//! computer when a run names Sharplight.

use super::*;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::events::CoreEvent;
use danywhere_core::speech_engine::StreamUpdate;

/// One frame as the recorder hands them out: 32 ms at 16 kHz.
const FRAME: [f32; 512] = [0.25; 512];

/// English dictations with the model whose id begins with `prefix`, held by
/// the helper: one run without a window names Sharplight (`--engine`), with
/// the setting off.
fn held_by_the_helper(prefix: &str) -> (Setup, Fakes) {
    let mut settings = settings(false);
    settings.selected_model = id(prefix);
    settings.selected_language = "en".to_string();
    let (test, fakes) = setup_on(settings, None, Journal::default());
    test.manager.force_engine(Some(Engine::Sharplight));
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
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert!(!test.runs.loads()[0].live);
    let info = test.manager.loaded_info().expect("a model is loaded");
    assert!(!info.capabilities.supports_streaming);
}

#[test]
fn a_model_a_server_holds_never_reads_as_streaming() {
    let mut settings = settings(false);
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

    // Its words show as the worker's stream shows them: confirmed, then
    // tentative, from a source that confirms at the end.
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
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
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
        assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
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

#[test]
fn a_file_streamed_in_the_helper_says_after_how_much_audio_its_first_text_showed() {
    let (test, _fakes) = held_by_the_helper(UNIFIED);
    let streams = test.runs.streams().clone();
    streams.answer_finish(Some("Heute prüfen wir"));
    let manager = test.manager.clone();
    let settings = test.settings.clone();
    // Six frames, one every 150 ms, as a recording hands them out slowed
    // down.
    let pace = Duration::from_millis(150);
    let streaming =
        std::thread::spawn(move || manager.stream_file(&[0.25; 6 * FRAME.len()], &settings, pace));

    // Blank text shows nothing.
    assert!(wait_until(|| streams.samples() >= 2 * FRAME.len()));
    assert!(streams.report(StreamUpdate::Partial("  ".to_string())));
    // The first text, once three frames are in.
    assert!(wait_until(|| streams.samples() >= 3 * FRAME.len()));
    assert!(streams.report(StreamUpdate::Partial(" Heute".to_string())));
    // A later one moves nothing.
    assert!(wait_until(|| streams.samples() >= 5 * FRAME.len()));
    assert!(streams.report(StreamUpdate::Final(" Heute prüfen".to_string())));

    let streamed = streaming.join().unwrap().unwrap();
    assert_eq!(streamed.text, "Heute prüfen wir");
    assert_eq!(streamed.streamed_by, Some(Engine::Sharplight));
    let first = streamed
        .first_text_after_audio
        .expect("the stream showed text while the file went");
    // Three frames of 32 ms had been handed over then, a fourth at most.
    let frame = Duration::from_millis(32);
    assert!(first >= 3 * frame && first <= 4 * frame, "{first:?}");
}

/// English dictations with the model whose id begins with `prefix` and the
/// setting on, on the computer `host` sets up (an Apple silicon Mac unless
/// it says otherwise), loaded with no run naming an engine.
fn by_the_setting_on(prefix: &str, host: impl Fn(&FakeHost)) -> (Setup, Fakes) {
    let mut settings = settings(true);
    settings.selected_model = id(prefix);
    settings.selected_language = "en".to_string();
    let (test, fakes) = setup_on(settings, None, Journal::default());
    host(&test.host);
    test.manager.load_model(&id(prefix)).unwrap();
    (test, fakes)
}

/// [`by_the_setting_on`] an Apple silicon Mac, where the rule hands both
/// models to the helper.
fn by_the_setting(prefix: &str) -> (Setup, Fakes) {
    by_the_setting_on(prefix, |_| {})
}

#[test]
fn with_the_setting_both_own_streams_are_held_by_the_helper_with_their_live_path() {
    for prefix in [NEMOTRON, UNIFIED] {
        let (test, _fakes) = by_the_setting(prefix);
        assert_eq!(
            test.manager.holding_engine(),
            Some(Engine::Sharplight),
            "{prefix}"
        );
        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(prefix),
                cpu_only: false,
                live: true,
            }],
            "{prefix}"
        );
        assert!(
            test.worker.loads().is_empty(),
            "{prefix}: {:?}",
            test.worker.loads()
        );
        let info = test.manager.loaded_info().expect("a model is loaded");
        assert!(info.capabilities.supports_streaming, "{prefix}");
    }
}

#[test]
fn with_the_setting_parakeet_unified_is_loaded_at_its_own_update_interval() {
    // What the helper's process is sent for the load: Parakeet Unified's
    // streams there update every 1040 ms, Nemotron's at the helper's own.
    let interval = |prefix: &str| {
        let (test, _fakes) = by_the_setting(prefix);
        let loads = test.runs.loads();
        assert_eq!(loads.len(), 1, "{prefix}: {loads:?}");
        let payload: serde_json::Value =
            serde_json::from_slice(&crate::speech_host::run_load_payload(&loads[0])).unwrap();
        payload.get("update_ms").cloned()
    };
    assert_eq!(interval(UNIFIED), Some(serde_json::json!(1040)));
    assert_eq!(interval(NEMOTRON), None);
}

#[test]
fn with_the_setting_a_recording_streams_in_the_helper_and_its_end_is_the_text() {
    for prefix in [NEMOTRON, UNIFIED] {
        let (test, _fakes) = by_the_setting(prefix);
        let streams = test.runs.streams();
        streams.answer_finish(Some(" Today we check"));
        record(&test, 3);
        assert!(
            wait_until(|| streams.samples() == 3 * FRAME.len()),
            "{prefix}: the stream in the helper hears the recording: {:?} begun, {} samples",
            streams.requests(),
            streams.samples()
        );
        let text = test
            .manager
            .transcribe_recording(vec![0.25; 3 * FRAME.len()], &test.settings)
            .unwrap()
            .text;
        assert_eq!(text, "Today we check", "{prefix}");
        assert!(
            test.runs.runs().is_empty(),
            "{prefix}: no run of the whole recording"
        );
        assert!(
            test.worker.runs().is_empty(),
            "{prefix}: {:?}",
            test.worker.runs()
        );
    }
}

#[test]
fn with_the_setting_on_windows_and_linux_both_are_held_by_the_helper_too() {
    // DanyWhere: both streamed their text through the helper out of a
    // package there, on the CPU (357 c).
    for prefix in [NEMOTRON, UNIFIED] {
        for (os, arch) in [
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "aarch64"),
        ] {
            let (test, _fakes) = by_the_setting_on(prefix, |host| host.on(os, arch));
            assert_eq!(
                test.manager.holding_engine(),
                Some(Engine::Sharplight),
                "{prefix} {os} {arch}"
            );
            assert_eq!(
                test.runs.loads(),
                vec![LoadRequest {
                    model: test.file(prefix),
                    cpu_only: false,
                    live: true,
                }],
                "{prefix} {os} {arch}"
            );
            assert!(
                test.worker.loads().is_empty(),
                "{prefix} {os} {arch}: {:?}",
                test.worker.loads()
            );
        }
    }
}

#[test]
fn with_the_setting_on_another_computer_both_stay_with_the_worker() {
    for prefix in [NEMOTRON, UNIFIED] {
        // DanyWhere: an Intel Mac; Windows and Linux have their rows since
        // 357 c.
        let (test, _fakes) = by_the_setting_on(prefix, |host| host.on("macos", "x86_64"));
        assert_eq!(
            test.manager.holding_engine(),
            Some(Engine::Worker),
            "{prefix}"
        );
        assert!(
            test.runs.loads().is_empty(),
            "{prefix}: {:?}",
            test.runs.loads()
        );
        assert_eq!(test.worker.loads(), vec![test.file(prefix)]);
    }
}

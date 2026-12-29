//! DanyWhere: the live overlay ends with the recording's final text. What
//! showed the words while the recording ran, the dictation's own stream, a
//! preview's model beside another model or a server's preview, has words
//! it never showed when the recording ends: the final text is the last
//! live text the overlay gets, so they show.

use super::*;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::events::CoreEvent;
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::settings::OverlayStyle;
use danywhere_core::speech_engine::StreamUpdate;

/// One frame as the recorder hands them out: 32 ms at 16 kHz.
const FRAME: [f32; 512] = [0.25; 512];
/// The frames each recording here has.
const FRAMES: usize = 3;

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

/// `text` as the final text shows: all of it confirmed.
fn final_text(text: &str) -> (String, String, bool) {
    (text.to_string(), String::new(), false)
}

/// Begins a recording's live decode with the stored settings and hands it
/// [`FRAMES`] frames.
fn record(test: &Setup) {
    test.manager.start_stream(test.settings.clone());
    feed(test);
}

/// [`record`] with a preview beside the dictation's model, once it hears
/// the recording.
fn record_previewed(test: &Setup) {
    test.manager.start_stream(test.settings.clone());
    let router = test.manager.stream_router();
    assert!(
        wait_until(|| router.previews()),
        "the preview begins with the recording"
    );
    feed(test);
}

/// Hands the recording's live decode [`FRAMES`] frames.
fn feed(test: &Setup) {
    let router = test.manager.stream_router();
    for _ in 0..FRAMES {
        router.feed(&FRAME);
    }
}

/// Ends the recording as a dictation's end does; its text.
fn end(test: &Setup) -> String {
    test.manager
        .transcribe_recording(vec![0.25; FRAMES * FRAME.len()], &test.settings)
        .expect("the recording is transcribed")
        .text
}

/// English dictations with Parakeet Unified, whose own stream runs in the
/// helper, under the live overlay.
fn own_stream() -> (Setup, Fakes) {
    let mut settings = settings();
    settings.selected_model = id(UNIFIED);
    settings.selected_language = "en".to_string();
    settings.overlay_style = OverlayStyle::Live;
    let (test, fakes) = setup_on(settings, None, Journal::default());
    test.manager.load_model(&id(UNIFIED)).unwrap();
    (test, fakes)
}

/// German dictations with Parakeet Ultra, which doesn't stream, under the
/// live overlay, with `preview` showing their words beside it.
fn previewed(preview: &RecordingPreview) -> (Setup, Fakes) {
    let mut settings = settings();
    settings.overlay_style = OverlayStyle::Live;
    settings.long_form_chunking = false;
    settings.live_preview_beside_model = true;
    let (test, fakes) = setup_previewed(
        settings,
        None,
        Journal::default(),
        &[],
        Some(Arc::new(preview.clone())),
    );
    test.manager.load_model(&id(ULTRA)).unwrap();
    (test, fakes)
}

/// Records with `preview` showing the words, which shows a part of them,
/// and ends the recording: the live texts from the moment it shows.
fn preview_then_end(preview: &RecordingPreview) -> Vec<(String, String, bool)> {
    let (test, fakes) = previewed(preview);
    record_previewed(&test);
    assert!(
        wait_until(|| preview.samples() == FRAMES * FRAME.len()),
        "the preview hears the recording"
    );
    fakes.events.take();
    assert!(preview.show("Heute prüfen", " wi"));
    assert_eq!(end(&test), RecordingRuns::TEXT);
    live_texts(fakes.events.take())
}

#[test]
fn the_last_words_of_the_dictations_own_stream_show_after_its_end() {
    let (test, fakes) = own_stream();
    let streams = test.runs.streams();
    // The stream's end has the words it hadn't shown yet.
    streams.answer_finish(Some("Heute prüfen wir den Plan"));
    record(&test);
    assert!(wait_until(|| streams.samples() == FRAMES * FRAME.len()));
    fakes.events.take();
    assert!(streams.report(StreamUpdate::Final("Heute prüfen".to_string())));

    assert_eq!(end(&test), "Heute prüfen wir den Plan");
    assert_eq!(
        live_texts(fakes.events.take()),
        vec![
            ("Heute prüfen".to_string(), String::new(), false),
            final_text("Heute prüfen wir den Plan"),
        ]
    );
}

#[test]
fn the_final_text_shows_after_a_preview_beside_the_dictations_model() {
    let preview = RecordingPreview::default();
    assert_eq!(
        preview_then_end(&preview),
        vec![
            ("Heute prüfen".to_string(), " wi".to_string(), true),
            final_text(RecordingRuns::TEXT),
        ],
        "the dictation's text replaces what the preview showed"
    );
}

#[test]
fn the_final_text_shows_after_a_servers_preview() {
    let preview = RecordingPreview::default();
    preview.run_in_a_server();
    assert_eq!(
        preview_then_end(&preview),
        vec![
            ("Heute prüfen".to_string(), " wi".to_string(), true),
            final_text(RecordingRuns::TEXT),
        ]
    );
}

#[test]
fn a_stream_that_gives_no_text_shows_the_run_of_the_whole_recording() {
    let (test, fakes) = own_stream();
    let streams = test.runs.streams();
    streams.answer_finish(None);
    record(&test);
    assert!(wait_until(|| streams.samples() == FRAMES * FRAME.len()));
    fakes.events.take();
    assert!(streams.report(StreamUpdate::Final("Heute".to_string())));

    assert_eq!(end(&test), RecordingRuns::TEXT);
    assert_eq!(
        live_texts(fakes.events.take()),
        vec![
            ("Heute".to_string(), String::new(), false),
            final_text(RecordingRuns::TEXT),
        ]
    );
}

#[test]
fn a_final_text_much_longer_than_the_live_text_shows_whole() {
    // As long as a recording of a second can hold: these are 96 ms, which
    // count as a second (`danywhere_core::speech_pace`).
    let long = "Heute prüfen wir den Plan. ".repeat(2);
    let (test, fakes) = own_stream();
    let streams = test.runs.streams();
    streams.answer_finish(Some(&long));
    record(&test);
    assert!(wait_until(|| streams.samples() == FRAMES * FRAME.len()));
    fakes.events.take();
    assert!(streams.report(StreamUpdate::Partial("Heute".to_string())));

    let text = end(&test);
    assert_eq!(text, long.trim());
    assert_eq!(
        live_texts(fakes.events.take()).last(),
        Some(&final_text(long.trim()))
    );
}

#[test]
fn an_empty_final_text_shows_nothing_new() {
    let preview = RecordingPreview::default();
    let (test, fakes) = previewed(&preview);
    test.runs.answer_run(Ok(RunText {
        text: "  ".to_string(),
        language: None,
        last: None,
    }));
    record_previewed(&test);
    assert!(wait_until(|| preview.samples() == FRAMES * FRAME.len()));
    fakes.events.take();
    assert!(preview.show("Heute", ""));
    assert_eq!(end(&test), "");
    assert_eq!(
        live_texts(fakes.events.take()),
        vec![("Heute".to_string(), String::new(), true)],
        "the overlay keeps what it showed, as before"
    );
}

#[test]
fn a_recording_without_live_text_shows_no_final_text() {
    // The compact pill: nothing showed the words, so the text isn't shown
    // either.
    let (test, fakes) = setup_on(settings(), None, Journal::default());
    test.manager.load_model(&id(ULTRA)).unwrap();
    record(&test);
    assert_eq!(end(&test), RecordingRuns::TEXT);
    assert!(live_texts(fakes.events.take()).is_empty());
}

#[test]
fn a_transcription_of_no_recording_shows_no_final_text() {
    // History's "Transcribe Again", a file: no recording, no overlay.
    let (test, fakes) = previewed(&RecordingPreview::default());
    fakes.events.take();
    test.manager
        .transcribe_batch(vec![0.25; FRAMES * FRAME.len()], &test.settings)
        .unwrap();
    assert!(live_texts(fakes.events.take()).is_empty());
}

#[test]
fn a_final_text_the_same_as_the_live_text_shows_unchanged() {
    // The stream had shown it all: the final text is what showed, now
    // confirmed, so nothing jumps.
    let (test, fakes) = own_stream();
    let streams = test.runs.streams();
    streams.answer_finish(Some("Heute prüfen wir"));
    record(&test);
    assert!(wait_until(|| streams.samples() == FRAMES * FRAME.len()));
    fakes.events.take();
    assert!(streams.report(StreamUpdate::Final("Heute prüfen wir".to_string())));

    assert_eq!(end(&test), "Heute prüfen wir");
    assert_eq!(
        live_texts(fakes.events.take()),
        vec![
            ("Heute prüfen wir".to_string(), String::new(), false),
            final_text("Heute prüfen wir"),
        ]
    );
}

//! DanyWhere: the piece being spoken goes to the server before the recording
//! ends (`super::super::super::ahead`): only beside a preview in the same
//! server, with the pieces a recording is cut into anyway, and with nothing
//! that depends on it.

use danywhere_audio::audio_toolkit::chunking::Chunker;
use danywhere_audio::audio_toolkit::vad::VadFrame;
use danywhere_audio::audio_toolkit::{SegmentThresholds, SpeechScorer, VoiceActivityDetector};
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::live_preview::PreviewUnavailable;
use danywhere_core::recognition::testing::{AheadEnd, AheadSeen};
use danywhere_core::settings::OverlayStyle;

use super::super::super::chunked::{ChunkSetup, ChunkedDecode, PendingSetup};
use super::super::super::live::LiveSession;
use super::*;

/// A server holds the dictation's model and takes audio while it is spoken.
fn server_that_takes_it_while_spoken() -> WithServer {
    let with = with_server();
    with.server_is_there();
    with.remote.take_runs_ahead();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    // The load takes back what was said of the server before.
    with.server_notices();
    with
}

/// A recording's live decode; `heard`: a server shows its preview.
fn live(with: &WithServer, heard: bool) -> LiveSession<'_> {
    with.test
        .manager
        .begin_live_decode(&id(ULTRA), with.test.settings.clone(), heard)
        .expect("a live decode")
}

/// Ends the recording after `samples`; its text.
fn text_of(session: LiveSession<'_>, samples: usize) -> String {
    session
        .finish(samples)
        .expect("no cancel")
        .expect("a live result")
        .text
}

/// The samples of every piece the server got whole.
fn whole(with: &WithServer) -> Vec<usize> {
    with.remote
        .runs()
        .into_iter()
        .map(|(samples, _)| samples)
        .collect()
}

fn in_german() -> RunRequest {
    RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    }
}

#[test]
fn the_piece_being_spoken_is_there_when_the_recording_ends() {
    let with = server_that_takes_it_while_spoken();
    let mut session = live(&with, true);
    for second in 1..=3 {
        session.feed(vec![0.0; SECOND]);
        assert_eq!(
            with.remote.ahead(),
            vec![AheadSeen {
                longest: 30 * SECOND,
                samples: second * SECOND,
                end: AheadEnd::Open,
            }],
            "the server has every second as soon as it is spoken"
        );
    }
    assert_eq!(text_of(session, 3 * SECOND), RecordingRuns::AHEAD_TEXT);
    assert_eq!(
        with.remote.ahead()[0].end,
        AheadEnd::Finished(in_german()),
        "its language is said at the end"
    );
    assert!(whole(&with).is_empty(), "nothing goes out twice");
}

#[test]
fn without_a_preview_in_the_server_nothing_goes_out_before_the_end() {
    let with = server_that_takes_it_while_spoken();
    let mut session = live(&with, false);
    session.feed(vec![0.0; 3 * SECOND]);
    assert!(with.remote.ahead().is_empty());
    assert_eq!(text_of(session, 3 * SECOND), SERVER_TEXT);
    assert!(with.remote.ahead().is_empty());
    assert_eq!(whole(&with), vec![3 * SECOND]);
}

#[test]
fn a_server_that_takes_audio_only_whole_gets_it_at_the_end() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    let mut session = live(&with, true);
    session.feed(vec![0.0; 3 * SECOND]);
    assert_eq!(text_of(session, 3 * SECOND), SERVER_TEXT);
    assert_eq!(whole(&with), vec![3 * SECOND]);
}

/// Whatever goes wrong with what was sent while it was spoken, the same
/// audio goes out whole, the server keeps the model, and nobody is told.
#[test]
fn a_piece_whose_upload_gave_no_text_goes_out_whole_and_nobody_notices() {
    for failure in [
        RunError::Failed("the Sharplight server answered 502".to_string()),
        RunError::Unreachable {
            reason: "no answer in time".to_string(),
            sent: true,
        },
    ] {
        let with = server_that_takes_it_while_spoken();
        with.remote.answer_ahead(Err(failure.clone()));
        let mut session = live(&with, true);
        session.feed(vec![0.0; 3 * SECOND]);
        assert_eq!(with.remote.ahead().len(), 1, "{failure:?}");
        assert_eq!(text_of(session, 3 * SECOND), SERVER_TEXT);
        assert_eq!(with.remote.runs(), vec![(3 * SECOND, in_german())]);
        assert!(with.server_notices().is_empty(), "{failure:?}");
        assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    }
}

/// Whisper's pieces are up to nine minutes: one of two minutes goes out
/// while it is spoken as one, and as one again when that gives no text.
#[test]
fn a_piece_of_minutes_goes_out_whole_again_too() {
    let mut whisper = settings();
    whisper.selected_model = id(TURBO);
    let with = with_server_and(whisper);
    with.link
        .connected(vec![offered("whisper-large-v3-turbo", false, true)]);
    with.remote.take_runs_ahead();
    with.test.manager.load_model(&id(TURBO)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with.remote.answer_ahead(Err(RunError::Failed(
        "the Sharplight server answered 429".to_string(),
    )));

    let mut session = with
        .test
        .manager
        .begin_live_decode(&id(TURBO), with.test.settings.clone(), true)
        .expect("a live decode");
    for _ in 0..120 {
        session.feed(vec![0.0; SECOND]);
    }
    let ahead = with.remote.ahead();
    assert_eq!(ahead.len(), 1, "{ahead:?}");
    assert_eq!(ahead[0].longest, 540 * SECOND);
    assert_eq!(ahead[0].samples, 120 * SECOND);
    assert_eq!(text_of(session, 120 * SECOND), SERVER_TEXT);
    assert_eq!(whole(&with), vec![120 * SECOND]);
}

#[test]
fn a_cancel_while_its_text_is_waited_for_runs_nothing_again() {
    let with = server_that_takes_it_while_spoken();
    with.remote.answer_ahead(Err(RunError::Cancelled));
    let mut session = live(&with, true);
    session.feed(vec![0.0; 3 * SECOND]);
    assert!(matches!(
        session.finish(3 * SECOND),
        Err(EngineError::Cancelled)
    ));
    assert_eq!(with.remote.ahead().len(), 1);
    assert!(whole(&with).is_empty());
}

#[test]
fn a_recording_that_is_cancelled_drops_what_is_on_its_way() {
    let with = server_that_takes_it_while_spoken();
    let mut session = live(&with, true);
    session.feed(vec![0.0; 3 * SECOND]);
    drop(session);
    let ahead = with.remote.ahead();
    assert_eq!(ahead.len(), 1);
    assert_eq!(ahead[0].end, AheadEnd::Dropped);
    assert!(whole(&with).is_empty());
}

/// Reads a frame's first sample as how sure it is of speech.
struct Scripted;

const FRAME: usize = 256;

impl VoiceActivityDetector for Scripted {
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> anyhow::Result<VadFrame<'a>> {
        Ok(VadFrame::Speech(frame))
    }

    fn frame_samples(&self) -> usize {
        FRAME
    }
}

impl SpeechScorer for Scripted {
    fn score(&mut self, frames: &[f32]) -> anyhow::Result<Vec<f32>> {
        Ok(frames.chunks(FRAME).map(|frame| frame[0]).collect())
    }

    fn segment_thresholds(&self) -> SegmentThresholds {
        SegmentThresholds::EARSHOT
    }
}

/// A recording's chunks, cut where its samples are zero.
fn chunks(with: &WithServer) -> ChunkedDecode<'_> {
    let manager = &with.test.manager;
    let settings = with.test.settings.clone();
    let info = manager.loaded_info().expect("the server holds the model");
    let setup = ChunkSetup::Pending(Box::new(PendingSetup {
        plan: manager.language_plan(&settings, &id(ULTRA), &info),
        info,
        settings,
    }));
    let cuts = Chunker::with_limits(
        Box::new(|| Ok(Box::new(Scripted) as Box<dyn SpeechScorer>)),
        manager.piece_limits(),
    );
    ChunkedDecode::new(
        manager,
        manager.cancels.mark(),
        setup,
        &id(ULTRA),
        manager.piece_limits(),
    )
    .sent_while_spoken(true)
    .cut_by(cuts)
}

/// `seconds` of speech with a second of silence from `pause` on, in the
/// pieces a recorder hands over.
fn speak(chunks: &mut ChunkedDecode<'_>, seconds: usize, pause: usize) {
    for at in (0..seconds * SECOND).step_by(2 * FRAME) {
        let silent = at >= pause * SECOND && at < (pause + 1) * SECOND;
        let end = (at + 2 * FRAME).min(seconds * SECOND);
        chunks.push(vec![if silent { 0.0 } else { 1.0 }; end - at]);
    }
}

#[test]
fn a_cut_while_recording_drops_it_and_the_rest_goes_out_while_it_is_spoken() {
    let with = server_that_takes_it_while_spoken();
    let mut chunks = chunks(&with);
    // A cut is certain once more than 35 s are open: in the pause, at 20.5 s.
    speak(&mut chunks, 40, 20);
    let cut = 20 * SECOND + SECOND / 2;
    let cuts = whole(&with);
    assert_eq!(cuts.len(), 1, "the piece before the cut went out whole");
    assert!(
        cuts[0].abs_diff(cut) < FRAME * 2,
        "cut at {} instead of {cut}",
        cuts[0]
    );
    let ahead = with.remote.ahead();
    assert_eq!(ahead.len(), 2, "{ahead:?}");
    assert_eq!(ahead[0].end, AheadEnd::Dropped);
    assert_eq!(ahead[1].end, AheadEnd::Open);
    assert_eq!(
        ahead[1].samples,
        40 * SECOND - cuts[0],
        "the next one has everything since the cut"
    );

    let (texts, _) = chunks.finish().expect("no failure");
    let texts: Vec<_> = texts
        .into_iter()
        .map(|decoded| decoded.transcript.text)
        .collect();
    assert_eq!(texts, [SERVER_TEXT, RecordingRuns::AHEAD_TEXT]);
    assert_eq!(whole(&with), cuts, "the rest isn't sent a second time");
}

/// 33 s are no piece: too long for one, and the cut isn't certain yet. Both
/// pieces go out at the end, as they always did.
#[test]
fn a_rest_that_is_two_pieces_goes_out_whole() {
    let with = server_that_takes_it_while_spoken();
    let mut chunks = chunks(&with);
    speak(&mut chunks, 33, 20);
    let ahead = with.remote.ahead();
    assert_eq!(ahead.len(), 1, "{ahead:?}");
    assert_eq!(ahead[0].end, AheadEnd::Dropped, "over 30 s it is given up");
    assert!(whole(&with).is_empty());

    let (texts, _) = chunks.finish().expect("no failure");
    assert_eq!(texts.len(), 2);
    let pieces = whole(&with);
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces.iter().sum::<usize>(), 33 * SECOND);
}

/// The whole way from the recorder's frames: with the preview in a server
/// the piece goes there while it is spoken, with this computer's own preview
/// it doesn't.
#[test]
fn the_recordings_frames_go_out_only_beside_a_preview_in_a_server() {
    for in_server in [true, false] {
        let mut settings = settings();
        settings.overlay_style = OverlayStyle::Live;
        settings.live_preview_beside_model = true;
        let mut with = with_server_and(settings.clone());
        with.server_is_there();
        with.remote.take_runs_ahead();
        let preview = RecordingPreview::default();
        if in_server {
            preview.run_in_a_server();
        }
        with.test.manager.host.preview = Some(Arc::new(preview.clone()));
        with.test.manager.load_model(&id(ULTRA)).unwrap();

        with.test.manager.start_stream(settings.clone());
        assert!(wait_until(|| preview.languages().len() == 1));
        let router = with.test.manager.stream_router();
        for _ in 0..4 {
            danywhere_core::audio_stream::LiveFrames::feed(router.as_ref(), &vec![0.0; SECOND / 2]);
        }
        if in_server {
            assert!(
                wait_until(|| with
                    .remote
                    .ahead()
                    .first()
                    .is_some_and(|ahead| ahead.samples == 2 * SECOND)),
                "{:?}",
                with.remote.ahead()
            );
        }
        let text = with
            .test
            .manager
            .transcribe_recording(vec![0.0; 2 * SECOND], &settings)
            .unwrap()
            .text;
        if in_server {
            assert_eq!(text, RecordingRuns::AHEAD_TEXT);
            assert!(whole(&with).is_empty());
        } else {
            assert_eq!(text, SERVER_TEXT);
            assert!(with.remote.ahead().is_empty());
        }
    }
}

// DanyWhere: the stream worker begins the piece being spoken only once a
// hold shortcut alone's press is a dictation (A245): until then its frames
// wait in memory, and a discard drops them unsent.

/// A server that takes the dictation's model's audio while it is spoken
/// and shows its preview, which counts what it gets.
fn previewed_in_the_server() -> (WithServer, RecordingPreview, AppSettings) {
    let preview = RecordingPreview::default();
    preview.run_in_a_server();
    let with = with_server_previewed(settings(), &[], Some(Arc::new(preview.clone())));
    with.server_is_there();
    with.remote.take_runs_ahead();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with.server_notices();
    let mut dictation = with.test.settings.clone();
    dictation.overlay_style = OverlayStyle::Live;
    dictation.live_preview_beside_model = true;
    assert!(with.test.manager.previews_beside_model(&dictation));
    (with, preview, dictation)
}

/// Hands the router `seconds` of audio in frames of 32 ms; how many
/// samples.
fn record(with: &WithServer, seconds: usize) -> usize {
    use danywhere_core::audio_stream::LiveFrames;
    let router = with.test.manager.stream_router();
    let frames = seconds * SECOND / 512;
    for _ in 0..frames {
        router.feed(&[0.0; 512]);
    }
    frames * 512
}

#[test]
fn a_held_back_recording_sends_no_piece_ahead_until_it_is_a_dictation_then_all_of_it() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    manager.hold_back_server_audio(true);
    manager.start_stream(dictation);
    let recorded = record(&with, 3);
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        with.remote.ahead().is_empty(),
        "no piece while it is held back"
    );
    assert!(preview.languages().is_empty(), "no preview begun");

    manager.let_server_audio_go();
    assert!(wait_until(|| preview.samples() == recorded));
    assert!(wait_until(|| with
        .remote
        .ahead()
        .first()
        .is_some_and(|seen| seen.samples == recorded)));
    let end = manager.finalize_live(recorded).expect("no cancel");
    assert_eq!(
        end.outcome.expect("a live result").text,
        RecordingRuns::AHEAD_TEXT,
        "the piece sent ahead was all of it"
    );
    assert!(whole(&with).is_empty(), "nothing goes out twice");
}

#[test]
fn a_held_back_recording_discarded_sends_nothing() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    manager.hold_back_server_audio(true);
    manager.start_stream(dictation);
    record(&with, 1);
    std::thread::sleep(Duration::from_millis(100));
    manager.cancel_stream();
    std::thread::sleep(Duration::from_millis(300));
    assert!(with.remote.ahead().is_empty());
    assert!(whole(&with).is_empty());
    assert!(preview.languages().is_empty(), "no preview begun");
    assert_eq!(preview.samples(), 0);
}

/// An end before the hold time (an end shortcut, remote control) makes
/// the press a dictation at once: its whole recording goes to the
/// server's text, none of it lost, though its preview never began.
#[test]
fn a_held_back_recording_that_ends_as_a_dictation_loses_nothing() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    manager.hold_back_server_audio(true);
    manager.start_stream(dictation);
    let recorded = record(&with, 2);
    std::thread::sleep(Duration::from_millis(100));
    let end = manager.finalize_live(recorded).expect("no cancel");
    assert_eq!(end.outcome.expect("a live result").text, SERVER_TEXT);
    assert_eq!(whole(&with), vec![recorded], "the whole recording");
    assert!(
        preview.languages().is_empty(),
        "no preview begun after its end"
    );
    assert!(with.remote.ahead().is_empty());
}

/// The server's preview can be gone by the time the press is a dictation:
/// the recording then shows no words, its text comes from the recording as
/// a whole, and no frame piles up in memory for a preview that never comes.
#[test]
fn a_held_back_recording_whose_preview_never_begins_keeps_nothing_in_memory() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    let router = manager.stream_router();
    manager.hold_back_server_audio(true);
    manager.start_stream(dictation);
    record(&with, 1);
    assert!(router.holds_back(), "held back until it is a dictation");

    preview.make_unavailable(PreviewUnavailable::NoHelper);
    manager.let_server_audio_go();

    let freed = wait_until(|| !router.holds_back());
    record(&with, 1);
    let piled_up = router.holds_back();
    assert!(router.is_open(), "the recording goes on");
    manager.cancel_stream();
    assert!(
        freed && !piled_up,
        "the frames wait on for a preview that never began"
    );
    assert!(preview.languages().is_empty(), "no preview begun");
}

/// Without holding back, as for every other start, the piece goes ahead
/// from the first frame on, as before.
#[test]
fn a_recording_that_holds_nothing_back_sends_the_piece_ahead_at_once() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    manager.hold_back_server_audio(false);
    manager.start_stream(dictation);
    let recorded = record(&with, 1);
    assert!(wait_until(|| with
        .remote
        .ahead()
        .first()
        .is_some_and(|seen| seen.samples == recorded)));
    assert!(
        wait_until(|| preview.languages().len() == 1),
        "its preview began"
    );
    manager.cancel_stream();
}

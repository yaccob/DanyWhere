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
        stays: false,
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

/// How long what was sent of a second while it was spoken is waited for
/// alone: 3.3 s.
fn wait() -> Duration {
    super::super::super::ahead::answer_within(SECOND)
}

/// An answer that never comes: a run that takes this long ends by a cancel
/// or by its own limit (a minute). A load here that takes this long leaves
/// the server's runs alone: this computer, which runs a piece the server
/// doesn't answer too (`tests/here_too.rs`), is never first.
const NEVER: Duration = Duration::from_secs(3600);

/// How long a dictation's end may take that doesn't wait for a run's whole
/// limit: far longer than the wait, however busy the machine, and half of
/// that limit. Which answer counted and which run was ended is told by the
/// text and `cut_short`, not by the time.
const SOON: Duration = Duration::from_secs(30);

/// A dictation of a second whose upload while it was spoken answers after
/// `ahead` and whose piece sent whole after `whole`: its text, and how long
/// its end took.
fn dictation(with: &WithServer, ahead: Duration, whole: Duration) -> (String, Duration) {
    dictation_of(with, SECOND, ahead, whole)
}

/// [`dictation`] of `samples`.
fn dictation_of(
    with: &WithServer,
    samples: usize,
    ahead: Duration,
    whole: Duration,
) -> (String, Duration) {
    with.remote.answer_after(whole, ahead);
    let mut session = live(with, true);
    session.feed(vec![0.0; samples]);
    let started = Instant::now();
    let text = text_of(session, samples);
    (text, started.elapsed())
}

/// After a dictation: nothing of the run that lost comes later, no run, no
/// notice and no change of who holds the model.
fn nothing_follows(with: &WithServer, runs: usize) {
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(with.remote.runs().len(), runs);
    assert!(with.server_notices().is_empty());
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
}

/// [`dictation`] whose upload while it was spoken answers once its piece
/// went out whole, which happens only after the wait for it: so it always
/// comes after that wait, whatever pauses the machine makes.
fn dictation_answered_late(with: &WithServer, whole_answers: Duration) -> (String, Duration) {
    std::thread::scope(|scope| {
        scope.spawn(|| {
            if wait_until(|| !whole(with).is_empty()) {
                with.remote.answer_after(whole_answers, Duration::ZERO);
            }
        });
        dictation(with, NEVER, whole_answers)
    })
}

/// The answer to what was sent while it was spoken comes a moment after
/// its wait ended (on a Mac, 2026-12-17: 3311 ms after a wait of 3309 ms,
/// and the piece sent whole then took 8911 ms): it is taken as soon as it
/// comes, and the piece sent whole is ended.
#[test]
fn an_answer_that_comes_after_its_wait_still_counts() {
    let with = server_that_takes_it_while_spoken();
    with.test.runs.load_after(NEVER);
    let (text, took) = dictation_answered_late(&with, NEVER);
    assert_eq!(text, RecordingRuns::AHEAD_TEXT);
    assert!(took < SOON, "{took:?}");
    assert_eq!(
        whole(&with),
        vec![SECOND],
        "the piece went out whole once as well, as a line that died needs: two requests"
    );
    assert_eq!(with.remote.cut_short(), 1, "the piece sent whole was ended");
    nothing_follows(&with, 1);
}

/// An empty first answer says that nothing was heard, and doesn't wait for
/// the other.
#[test]
fn an_empty_first_answer_wins_too() {
    let with = server_that_takes_it_while_spoken();
    with.test.runs.load_after(NEVER);
    with.remote.answer_ahead(Ok(RunText {
        text: String::new(),
        language: None,
        last: None,
    }));
    let (text, took) = dictation_answered_late(&with, NEVER);
    assert_eq!(text, "");
    assert!(took < SOON, "{took:?}");
    assert_eq!(with.remote.cut_short(), 1);
    nothing_follows(&with, 1);
}

/// Where the piece sent whole answers first, its text counts, and what was
/// sent while it was spoken is ended.
#[test]
fn the_piece_sent_whole_counts_where_it_answers_first() {
    let with = server_that_takes_it_while_spoken();
    with.test.runs.load_after(NEVER);
    let (text, took) = dictation(&with, NEVER, Duration::from_millis(100));
    assert_eq!(text, SERVER_TEXT);
    assert!(took < SOON, "{took:?}");
    assert_eq!(
        with.remote.cut_short(),
        1,
        "the upload while spoken was ended"
    );
    nothing_follows(&with, 1);
}

/// What was sent while it was spoken fails: the piece sent whole counts,
/// as it did when the upload failed and the piece went out whole after it.
#[test]
fn where_the_upload_while_spoken_fails_the_piece_sent_whole_counts() {
    let with = server_that_takes_it_while_spoken();
    with.test.runs.load_after(NEVER);
    with.remote
        .answer_ahead(Err(RunError::Failed("the server answered 502".to_string())));
    // Long after the upload failed, on a busy machine too.
    let (text, _) = dictation_answered_late(&with, Duration::from_secs(4));
    assert_eq!(text, SERVER_TEXT);
    assert_eq!(with.remote.cut_short(), 0);
}

/// The piece sent whole fails while what was sent while it was spoken still
/// has no answer: the failure counts at once and the upload is ended, as
/// before, when the upload was dropped after its wait and only the piece
/// sent whole was waited for. A busy server whose upload hangs costs no
/// minute (the review of 2026-12-17: 60 s instead of 3.3 s).
#[test]
fn where_the_piece_sent_whole_fails_its_failure_counts_at_once() {
    let failures = [
        RunError::Failed("the Sharplight server answered 503".to_string()),
        RunError::Unreachable {
            reason: "connection refused".to_string(),
            sent: false,
        },
    ];
    for failure in failures {
        let outcome = |hangs: bool| {
            let with = server_that_takes_it_while_spoken();
            // This computer's run beside it isn't there before the failure.
            with.test.runs.load_after(Duration::from_secs(1));
            with.remote.answer_run(Err(failure.clone()));
            let ahead = if hangs {
                NEVER
            } else {
                with.remote
                    .answer_ahead(Err(RunError::Failed("the server answered 502".to_string())));
                Duration::ZERO
            };
            let (text, took) = dictation(&with, ahead, Duration::ZERO);
            if hangs {
                assert!(took < SOON, "{failure:?}: {took:?}");
                assert_eq!(
                    with.remote.cut_short(),
                    1,
                    "{failure:?}: the upload was ended"
                );
            }
            (
                text,
                with.server_notices(),
                with.test.manager.holding_engine(),
                whole(&with),
            )
        };
        assert_eq!(outcome(true), outcome(false), "{failure:?}");
    }
}

/// Both fail: what follows is what followed before, when the upload while
/// spoken failed within its wait and the piece sent whole failed.
#[test]
fn where_both_fail_all_goes_on_as_before() {
    let failed = || Err(RunError::Failed("the server answered 502".to_string()));
    let outcome = |late: bool| {
        let with = server_that_takes_it_while_spoken();
        with.test.runs.load_after(Duration::from_secs(1));
        with.remote.answer_ahead(failed());
        with.remote.answer_run(failed());
        let whole_answers = Duration::from_millis(300);
        let (text, _) = if late {
            dictation_answered_late(&with, whole_answers)
        } else {
            dictation(&with, Duration::ZERO, whole_answers)
        };
        (
            text,
            with.server_notices(),
            with.test.manager.holding_engine(),
            whole(&with),
        )
    };
    assert_eq!(outcome(true), outcome(false));
}

/// A dictation whose upload while spoken answers in time sends one request.
#[test]
fn an_answer_in_time_is_one_request() {
    let with = server_that_takes_it_while_spoken();
    // 29 s, whose answer is waited for 11.7 s before the piece goes out whole.
    let samples = 29 * SECOND;
    let (text, _) = dictation_of(&with, samples, Duration::from_millis(300), Duration::ZERO);
    assert_eq!(text, RecordingRuns::AHEAD_TEXT);
    assert!(whole(&with).is_empty());
    assert_eq!(with.remote.cancels(), 0);
}

/// The person's cancel ends both.
#[test]
fn a_cancel_ends_both() {
    let with = server_that_takes_it_while_spoken();
    with.test.runs.load_after(NEVER);
    with.remote.answer_after(NEVER, NEVER);
    let mut session = live(&with, true);
    session.feed(vec![0.0; SECOND]);
    let started = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // Once both are under way.
            assert!(wait_until(|| with.remote.runs().len() == 1));
            std::thread::sleep(Duration::from_millis(100));
            with.test.manager.cancel_transcription();
        });
        assert!(matches!(
            session.finish(SECOND),
            Err(EngineError::Cancelled)
        ));
    });
    let took = started.elapsed();
    assert!(took < SOON, "{took:?}");
    assert_eq!(with.remote.cut_short(), 2, "both requests ended");
    assert_eq!(whole(&with), vec![SECOND]);
}

/// Both requests carry the same request: language and word lists; the
/// model is the one the engine holds for both. The step says the server
/// wrote the text, as for one request.
#[test]
fn both_requests_ask_alike_and_history_names_the_server() {
    let mut settings = settings_with_words(TURBO);
    settings.overlay_style = OverlayStyle::Live;
    settings.live_preview_beside_model = true;
    let mut with = with_server_and(settings.clone());
    with.link
        .connected(vec![offered("whisper-large-v3-turbo", false, true)]);
    with.remote.take_runs_ahead();
    with.remote.answer_load(Ok(loaded_by_todays_helper(false)));
    let preview = RecordingPreview::default();
    preview.run_in_a_server();
    with.test.manager.host.preview = Some(Arc::new(preview.clone()));
    with.test.manager.load_model(&id(TURBO)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with.remote.answer_after(Duration::from_millis(100), NEVER);
    with.test.runs.load_after(NEVER);

    with.test.manager.start_stream(settings.clone());
    assert!(wait_until(|| preview.languages().len() == 1));
    let router = with.test.manager.stream_router();
    danywhere_core::audio_stream::LiveFrames::feed(router.as_ref(), &vec![0.0; SECOND]);
    assert!(wait_until(|| with
        .remote
        .ahead()
        .first()
        .is_some_and(|ahead| ahead.samples == SECOND)));
    let transcription = with
        .test
        .manager
        .transcribe_recording(vec![0.0; SECOND], &settings)
        .expect("a text");

    let runs = with.remote.runs();
    assert_eq!(runs.len(), 1);
    assert!(!runs[0].1.vocabulary.is_empty(), "{:?}", runs[0].1);
    assert_eq!(
        with.remote.ahead()[0].end,
        AheadEnd::Finished(runs[0].1.clone())
    );
    assert_eq!(transcription.text, SERVER_TEXT);
    let server = transcription.server.expect("the server's part");
    assert!(server.sent, "{server:?}");
    assert_eq!(server.name.as_deref(), Some(SERVER_NAME));
}

/// What a dictation loses in time where the server refuses the connection:
/// nothing waits. Told with 29 s of audio, whose upload would be waited for
/// 11.7 s, which no busy machine takes for the two refusals.
#[test]
fn a_server_that_refuses_costs_no_time() {
    let with = server_that_takes_it_while_spoken();
    let refused = || {
        Err(RunError::Unreachable {
            reason: "connection refused".to_string(),
            sent: false,
        })
    };
    with.remote.answer_ahead(refused());
    with.remote.answer_run(refused());
    let samples = 29 * SECOND;
    let (_, took) = dictation_of(&with, samples, Duration::ZERO, Duration::ZERO);
    let wait = super::super::super::ahead::answer_within(samples);
    assert!(took < wait, "{took:?}");
    assert_eq!(whole(&with), vec![samples], "it went out whole at once");
}

/// What a dictation of a second loses in time where the server takes the
/// connection and never answers: the wait and this computer's own run
/// (`here_too`), not a run's whole limit after the wait, as it was.
#[test]
fn a_server_that_never_answers_costs_the_wait_and_a_run_here() {
    let with = server_that_takes_it_while_spoken();
    let (text, took) = dictation(&with, NEVER, NEVER);
    assert_eq!(text, RecordingRuns::TEXT);
    assert!(took >= wait() - Duration::from_millis(50), "{took:?}");
    assert!(took < SOON, "{took:?}");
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

/// `dictation`'s settings where the same model runs on this computer alone.
fn on_this_computer(dictation: &AppSettings) -> AppSettings {
    let mut here = dictation.clone();
    here.selected_model = danywhere_core::model_choice::on_this_computer(&id(ULTRA));
    here
}

/// Another application comes to the front while it is spoken. Where its profile
/// may end the recording on this computer, the server gets no more of it, neither
/// at once nor as its last piece, and all of it is heard where the end says; where
/// it can't, nothing changes.
#[test]
fn once_the_profile_in_front_may_end_it_here_the_server_gets_no_more_and_the_end_all_of_it() {
    let mut wrong = Vec::new();
    for (may_end_here, after, back, ends_here, text) in [
        (false, 1, 0, false, RecordingRuns::AHEAD_TEXT),
        (true, 1, 0, false, SERVER_TEXT),
        (true, 1, 1, false, SERVER_TEXT),
        (true, 1, 0, true, RecordingRuns::TEXT),
        (true, 0, 0, true, RecordingRuns::TEXT),
    ] {
        let (with, preview, dictation) = previewed_in_the_server();
        let manager = &with.test.manager;
        let here = on_this_computer(&dictation);
        let ahead = || with.remote.ahead().iter().map(|seen| seen.samples).sum();
        manager.start_stream(dictation.clone());
        assert!(wait_until(|| manager.stream_router().previews()));
        let before = record(&with, 1);
        assert!(wait_until(
            || (preview.samples(), ahead()) == (before, before)
        ));

        manager.profile_in_front(if may_end_here { &here } else { &dictation });
        let there = record(&with, after);
        if back > 0 {
            manager.profile_in_front(&dictation);
        }
        let back = record(&with, back);
        let recorded = before + there + back;
        let ends_with = if ends_here { &here } else { &dictation };
        if ends_here {
            manager.load_wanted_model_after_current(&here.selected_model, true);
        }
        let heard = manager.transcribe_recording(vec![0.0; recorded], ends_with);
        let samples = |runs: &RecordingRuns| -> Vec<usize> {
            runs.runs()
                .into_iter()
                .map(|(samples, _)| samples)
                .collect()
        };
        let found = (
            heard.expect("a text").text,
            [preview.samples(), ahead()],
            [samples(&with.remote), samples(&with.test.runs)],
        );
        // Back in the first profile the words show again, the pieces stay out.
        let went = if may_end_here {
            [before + back, before]
        } else {
            [recorded, recorded]
        };
        let all = |it: bool| if it { vec![recorded] } else { vec![] };
        let said = (
            text.to_string(),
            went,
            [all(may_end_here && !ends_here), all(ends_here)],
        );
        if found != said {
            let row = (may_end_here, after, back, ends_here);
            wrong.push(format!("{row:?}: {found:?}, not {said:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 5:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What was spoken while the profile in front may end the recording here goes to
/// the server neither then nor later. The first profile can be in front again
/// before the worker comes to those frames: it waits for the press to be a
/// dictation, or for the model's load, and it sends a whole piece at a time.
#[test]
fn what_is_spoken_while_it_may_end_here_stays_out_however_late_the_worker_comes_to_it() {
    let mut wrong = Vec::new();
    for behind in ["the press", "the load"] {
        let (with, preview, dictation) = previewed_in_the_server();
        let manager = &with.test.manager;
        let loading = (behind == "the load").then(|| manager.try_start_loading());
        manager.hold_back_server_audio(behind == "the press");
        manager.start_stream(dictation.clone());
        assert!(wait_until(|| manager.stream_router().holds_back()));
        let before = record(&with, 1);
        manager.profile_in_front(&on_this_computer(&dictation));
        let there = record(&with, 1);
        manager.profile_in_front(&dictation);
        let back = record(&with, 1);
        drop(loading);
        manager.let_server_audio_go();
        assert!(wait_until(|| manager.stream_router().previews()));

        // The worker comes to the end only after every frame before it.
        let end = manager.finalize_live(before + there + back);
        let live = end.expect("no cancel").outcome.is_some();
        let ahead: usize = with.remote.ahead().iter().map(|seen| seen.samples).sum();
        let found = (preview.samples(), ahead, live);
        let said = (before + back, before, false);
        if found != said {
            wrong.push(format!("behind {behind}: {found:?}, not {said:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What a hold shortcut's press holds back stays here too where another
/// application came to the front before the press was a dictation.
#[test]
fn a_held_back_recording_goes_nowhere_where_the_profile_in_front_may_end_it_here() {
    let (with, preview, dictation) = previewed_in_the_server();
    let manager = &with.test.manager;
    let here = on_this_computer(&dictation);
    manager.hold_back_server_audio(true);
    manager.start_stream(dictation);
    let held_back = record(&with, 1);
    manager.profile_in_front(&here);
    manager.let_server_audio_go();
    assert!(wait_until(|| !manager.stream_router().holds_back()));
    let recorded = held_back + record(&with, 1);
    let end = manager.finalize_live(recorded).expect("no cancel");
    let went = (preview.samples(), with.remote.ahead().len(), whole(&with));
    assert_eq!(went, (0, 0, vec![]));
    assert!(end.outcome.is_none(), "all of it is heard at its end");
}

/// A recording this computer transcribes goes nowhere, whichever profile is in
/// front: its words show on and its pieces are decoded while it is spoken.
#[test]
fn a_recording_heard_here_goes_on_whichever_profile_is_in_front() {
    let preview = RecordingPreview::default();
    let with = with_server_previewed(settings(), &[], Some(Arc::new(preview.clone())));
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));
    let mut dictation = with.test.settings.clone();
    dictation.overlay_style = OverlayStyle::Live;
    dictation.live_preview_beside_model = true;
    manager.start_stream(dictation.clone());
    assert!(wait_until(|| manager.stream_router().previews()));
    let before = record(&with, 1);
    manager.profile_in_front(&on_this_computer(&dictation));
    let recorded = before + record(&with, 1);
    assert_eq!(preview.samples(), recorded, "its words show on");
    let end = manager.finalize_live(recorded).expect("no cancel");
    let text = end.outcome.expect("the live decode's").text;
    assert_eq!(text, RecordingRuns::TEXT);
}

/// The piece sent whole after what went while it was spoken gave no text,
/// or no answer within its wait, is a run of its own with the whole limit:
/// it tells its limit again as it begins, so the keys typed meanwhile wait
/// for it.
#[test]
fn a_piece_sent_whole_after_its_wait_tells_its_limit_again() {
    for ahead in [None, Some(NEVER)] {
        let with = server_that_takes_it_while_spoken();
        with.test.runs.load_after(NEVER);
        let _runs = with.test.manager.runs_for(Some(7));
        let before = with.surface.told_steps().len();
        if ahead.is_none() {
            with.remote.answer_ahead(Err(RunError::Failed(
                "the Sharplight server answered 502".to_string(),
            )));
        }
        let mut session = live(&with, true);
        with.remote
            .answer_after(Duration::from_millis(400), ahead.unwrap_or_default());
        session.feed(vec![0.0; SECOND]);
        text_of(session, SECOND);
        let told = with.surface.told_steps()[before..].to_vec();
        assert_eq!(told.len(), 2, "{ahead:?}: {told:?}");
        assert_eq!(told[0], told[1], "{ahead:?}: {told:?}");
    }
}

/// The sentence a model makes up for the quiet moment at the end falls away
/// from the text of a piece sent while it was spoken as well
/// (`danywhere_core::made_up_ending`).
#[test]
fn a_made_up_ending_falls_away_from_a_piece_sent_while_it_was_spoken() {
    use super::made_up_ending::{ending_at, said_after_a_pause, IN_THE_QUIET, ONCE, TWICE};
    let with = server_that_takes_it_while_spoken();
    with.remote.answer_ahead(ending_at(TWICE, IN_THE_QUIET));
    let samples = said_after_a_pause();
    let mut session = live(&with, true);
    session.feed(samples.clone());
    assert_eq!(text_of(session, samples.len()), ONCE);
    assert!(whole(&with).is_empty(), "nothing goes out twice");
}

//! DanyWhere: a server that takes a piece and doesn't answer it
//! (`super::super::here_too`). One that hangs looks like one that still
//! computes, loads its model or has a queue, so neither is given up: this
//! computer runs the same audio beside it, and the first text counts, once.

use danywhere_core::server_sign::Holder;
use danywhere_core::surface::testing::ToldStep;

use super::super::super::ahead::answer_within;
use super::*;

/// An answer that never comes, and a load that never ends.
const NEVER: Duration = Duration::from_secs(3600);

/// Far longer than the wait for a short piece, half of a run's least limit.
const SOON: Duration = Duration::from_secs(30);

/// A server that holds the dictation's model.
fn server_holds_it() -> WithServer {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    // The load takes back what was said of the server before.
    with.server_notices();
    with
}

/// A dictation of `seconds`: its text, and how long it took.
fn dictate(with: &WithServer, seconds: usize) -> (anyhow::Result<String>, Duration) {
    let started = Instant::now();
    let text = with.test.dictate(seconds);
    let took = started.elapsed();
    eprintln!("{seconds} s of audio: {took:?}");
    (text, took)
}

/// The server wrote the text and keeps the model; what this computer began
/// is ended, and nobody is told.
fn the_server_keeps_it(with: &WithServer) {
    let manager = &with.test.manager;
    assert_eq!(manager.holding_engine(), Some(Engine::Server));
    assert!(lock(&manager.sharplight.held).is_none(), "none held here");
    assert!(with.test.runs.unloads() > 0, "the helper let go");
    assert!(with.server_notices().is_empty(), "nobody is told");
    let (loads, runs) = (with.test.runs.loads().len(), with.test.runs.runs().len());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(with.test.runs.loads().len(), loads, "nothing goes on here");
    assert_eq!(with.test.runs.runs().len(), runs, "nothing goes on here");
}

#[test]
fn a_server_that_never_answers_costs_the_wait_and_this_computers_run() {
    let with = server_holds_it();
    with.remote.answer_after(NEVER, NEVER);

    let (text, took) = dictate(&with, 1);

    assert_eq!(text.unwrap(), RecordingRuns::TEXT);
    assert!(took < SOON, "{took:?}");
    assert_eq!(with.remote.runs().len(), 1, "it went out once");
    assert_eq!(with.remote.cut_short(), 1, "the server's run is ended");
    assert_eq!(with.test.runs.loads().len(), 1);
    assert_eq!(with.test.runs.runs().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.server_notices(), vec![said_so()]);

    // The server would answer after all: the dictation has its one text.
    with.remote.answer_after(Duration::ZERO, Duration::ZERO);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(with.remote.runs().len(), 1);
    assert_eq!(with.test.runs.runs().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert!(with.server_notices().is_empty());
}

/// The next pieces and dictations don't each wait for a server that hangs:
/// they are this computer's for the pause after a busy server. After it the
/// model goes back by itself, although the link, which had the server
/// answering all along, has no news.
#[test]
fn after_an_unanswered_piece_the_model_stays_here_for_a_pause_and_goes_back() {
    let with = server_holds_it();
    let pause = with
        .test
        .manager
        .pause_after_refusal_moved(Duration::from_secs(60));
    with.remote.answer_after(NEVER, NEVER);
    assert_eq!(dictate(&with, 1).0.unwrap(), RecordingRuns::TEXT);

    assert_eq!(dictate(&with, 1).0.unwrap(), RecordingRuns::TEXT);
    assert_eq!(with.remote.runs().len(), 1, "the server isn't asked again");
    assert!(with.test.manager.kept_back().is_some());
    assert!(matches!(with.test.manager.holder(), Holder::Here { .. }));

    pause.pass(Duration::from_secs(61));
    assert!(
        wait_until(|| with.test.manager.holder() == Holder::Loading),
        "the model goes back at its next use"
    );
}

/// A server that computes for longer than the wait, at a long recording:
/// it isn't given up, and its text counts where it is first.
#[test]
fn a_long_dictation_the_server_still_computes_gets_the_servers_text() {
    let with = server_holds_it();
    with.test.runs.load_after(NEVER);
    let seconds = 29;
    let computes = answer_within(seconds * SECOND) + Duration::from_secs(3);
    with.remote.answer_after(computes, computes);

    let (text, took) = dictate(&with, seconds);

    assert_eq!(text.unwrap(), SERVER_TEXT);
    assert!(took >= computes, "{took:?}");
    assert_eq!(with.remote.cut_short(), 0, "the server's run went on");
    assert_eq!(with.test.runs.loads().len(), 1, "one load here, ended");
    the_server_keeps_it(&with);
}

/// A server that loads its model first (a queue looks the same) answers a
/// short piece long after the wait. This computer had begun to run it.
#[test]
fn a_cold_model_at_the_server_gets_the_time_it_takes() {
    let with = server_holds_it();
    with.test.runs.answer_after(NEVER, NEVER);
    let loads = answer_within(SECOND) + Duration::from_secs(5);
    with.remote.answer_after(loads, loads);

    let (text, _) = dictate(&with, 1);

    assert_eq!(text.unwrap(), SERVER_TEXT);
    assert_eq!(with.remote.cut_short(), 0, "the server's run went on");
    assert_eq!(with.test.runs.cut_short(), 1, "the run here is ended");
    the_server_keeps_it(&with);
}

/// This computer can't run it (its helper fails on every device): the
/// server is waited for, as long as its run may take.
#[test]
fn where_this_computer_fails_the_server_is_waited_for() {
    let with = server_holds_it();
    for _ in 0..4 {
        with.test
            .runs
            .answer_load(Err("no memory".to_string().into()));
    }
    let late = answer_within(SECOND) + Duration::from_secs(2);
    with.remote.answer_after(late, late);

    assert_eq!(dictate(&with, 1).0.unwrap(), SERVER_TEXT);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    assert!(with.server_notices().is_empty());
}

/// The server fails while this computer already runs the piece: that run
/// goes on, and nothing is loaded a second time.
#[test]
fn a_server_that_fails_meanwhile_leaves_the_run_here_alone() {
    let with = server_holds_it();
    with.test.runs.load_after(Duration::from_secs(3));
    with.remote
        .answer_run(Err(RunError::Failed("the server answered 500".to_string())));
    let late = answer_within(SECOND) + Duration::from_secs(1);
    with.remote.answer_after(late, late);

    assert_eq!(dictate(&with, 1).0.unwrap(), RecordingRuns::TEXT);
    assert_eq!(with.test.runs.loads().len(), 1);
    assert_eq!(with.test.runs.runs().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.test.manager.kept_back(), None, "it failed the run");
}

/// Escape ends both, this computer's load too.
#[test]
fn a_cancel_ends_both_runs() {
    let with = server_holds_it();
    with.remote.answer_after(NEVER, NEVER);
    with.test.runs.load_after(NEVER);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(answer_within(SECOND) + Duration::from_secs(1));
            with.test.manager.cancel_transcription();
        });
        let (text, took) = dictate(&with, 1);
        assert!(cancelled(&text), "{text:?}");
        assert!(took < SOON, "{took:?}");
    });
    assert!(with.test.runs.runs().is_empty());
    the_server_keeps_it(&with);
}

/// A model without its files here is the server's alone: nothing is loaded
/// here, and the server has its whole time.
#[test]
fn a_model_without_files_here_waits_for_the_server_alone() {
    let with = with_server_missing(settings(), &[ULTRA]);
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    let late = answer_within(SECOND) + Duration::from_secs(2);
    with.remote.answer_after(late, late);

    assert_eq!(dictate(&with, 1).0.unwrap(), SERVER_TEXT);
    assert!(with.test.runs.loads().is_empty());
}

/// An answer within the wait has nothing begun here.
#[test]
fn a_server_that_answers_in_time_has_nothing_run_here() {
    let with = server_holds_it();
    let within = Duration::from_millis(500);
    with.remote.answer_after(within, within);
    assert_eq!(dictate(&with, 1).0.unwrap(), SERVER_TEXT);
    assert!(with.test.runs.loads().is_empty());
}

/// "Forward Typed Keys" holds what was typed as long as either run may
/// still take, also once only this computer's is left.
#[test]
fn the_run_here_tells_its_limit_once_it_is_the_only_one() {
    let with = server_holds_it();
    let manager = &with.test.manager;
    let _runs = manager.runs_for(Some(7));
    let before = with.surface.told_steps().len();
    with.test.runs.load_after(Duration::from_secs(2));
    with.remote
        .answer_run(Err(RunError::Failed("the server answered 500".to_string())));
    let late = answer_within(SECOND) + Duration::from_secs(1);
    with.remote.answer_after(late, late);
    manager
        .transcribe(vec![0.0; SECOND], &with.test.settings)
        .unwrap();
    let told = with.surface.told_steps()[before..].to_vec();
    assert_eq!(told.len(), 2, "{told:?}");
    let ToldStep::Own(session, limit) = told[1];
    assert_eq!(session, Some(7), "{told:?}");
    assert!(limit >= LOAD_LIMIT, "{told:?}");
}

/// An Escape whose end of the run here arrives before the server's: the
/// server keeps the model, and this computer doesn't hold it as well.
#[test]
fn a_cancel_that_ends_the_run_here_first_leaves_nothing_held_here() {
    let with = server_holds_it();
    with.remote.answer_after(NEVER, NEVER);
    let manager = with.test.manager.clone();
    // Only the mark: the server's run doesn't hear of it by itself.
    *lock(&with.test.helper.during_run) = Some(Box::new(move || manager.cancels.cancel()));

    let (text, took) = dictate(&with, 1);

    assert!(cancelled(&text), "{text:?}");
    assert!(took < SOON, "{took:?}");
    assert_eq!(with.remote.cut_short(), 1, "the server's run is ended");
    the_server_keeps_it(&with);
}

/// The same once the server failed the piece and only the run here is left.
#[test]
fn a_cancel_after_the_server_failed_leaves_nothing_held_here() {
    let with = server_holds_it();
    with.remote
        .answer_run(Err(RunError::Failed("the server answered 500".to_string())));
    let late = answer_within(SECOND) + Duration::from_millis(500);
    with.remote.answer_after(late, late);
    with.test.runs.answer_after(NEVER, NEVER);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(late + Duration::from_secs(1));
            with.test.manager.cancel_transcription();
        });
        let (text, _) = dictate(&with, 1);
        assert!(cancelled(&text), "{text:?}");
    });
    the_server_keeps_it(&with);
}

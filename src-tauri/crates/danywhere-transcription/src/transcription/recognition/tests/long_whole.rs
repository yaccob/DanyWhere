//! DanyWhere: a recording that isn't to be cut (the setting
//! `long_form_chunking` off, or a model whose own stream writes the text and
//! which gets a whole clip in one run) and is longer than the helper takes
//! in one frame. It stays with the engine that holds the model, cut at
//! pauses into pieces of up to nine minutes
//! (`danywhere_core::decode_policy::whole_limits`); before, the worker
//! loaded the model and ran it.

use super::*;

/// The length of every run `runs` got, in samples.
fn lengths(runs: &RecordingRuns) -> Vec<usize> {
    runs.runs().iter().map(|(len, _)| *len).collect()
}

/// German dictations with the model whose id begins with `prefix`, its long
/// recordings not to be cut.
fn uncut(prefix: &str) -> AppSettings {
    let mut settings = settings(true);
    settings.selected_model = id(prefix);
    settings.long_form_chunking = false;
    settings
}

/// The helper holds Parakeet Ultra, whose long recordings aren't to be cut.
fn in_the_helper() -> Setup {
    let test = setup_with(uncut(ULTRA));
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    test
}

/// Every piece fits the helper's frame, and together they are `seconds`.
fn assert_pieces(pieces: &[usize], seconds: usize) {
    assert!(pieces.len() >= 2, "{pieces:?}");
    assert!(
        pieces.iter().all(|len| *len <= MAX_RUN_SAMPLES),
        "{pieces:?}"
    );
    assert_eq!(pieces.iter().sum::<usize>(), seconds * SECOND);
}

#[test]
fn an_uncut_recording_the_helper_takes_whole_is_one_run() {
    let test = in_the_helper();

    test.dictate(540).unwrap();

    assert_eq!(lengths(&test.runs), vec![540 * SECOND]);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn an_uncut_recording_past_nine_minutes_stays_with_the_helper() {
    let test = in_the_helper();

    test.dictate(600).unwrap();

    assert_pieces(&lengths(&test.runs), 600);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn a_streaming_models_clip_past_nine_minutes_stays_with_the_helper() {
    // It gets a whole clip in one run whatever the setting says.
    let mut settings = settings(false);
    settings.selected_model = id(NEMOTRON);
    settings.long_form_chunking = true;
    let test = setup_with(settings);
    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(&id(NEMOTRON)).unwrap();

    test.dictate(600).unwrap();

    assert_pieces(&lengths(&test.runs), 600);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

/// A server holds Parakeet Ultra, whose long recordings aren't to be cut.
fn on_a_server() -> WithServer {
    let with = with_server_and(uncut(ULTRA));
    with.link
        .connected(vec![offered("parakeet-ultra", false, true)]);
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with
}

#[test]
fn an_uncut_recording_past_nine_minutes_reaches_a_server_in_the_same_pieces() {
    let with = on_a_server();

    with.test.dictate(600).unwrap();

    assert_pieces(&lengths(&with.remote), 600);
    assert!(with.test.worker.runs().is_empty());
}

#[test]
fn a_piece_a_server_fails_fits_the_helper_of_this_computer() {
    let with = on_a_server();
    with.remote
        .answer_run(Err(RunError::Failed("the server's engine ended".into())));

    with.test.dictate(600).unwrap();

    // The helper runs the piece the server failed and those after it.
    assert_pieces(&lengths(&with.test.runs), 600);
    assert!(
        with.test.worker.runs().is_empty(),
        "{:?}",
        with.test.worker.runs()
    );
}

#[test]
fn the_worker_still_gets_an_uncut_recording_whole() {
    let mut settings = uncut(ULTRA);
    settings.recognition_through_sharplight = false;
    let test = setup_with(settings);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

    test.dictate(600).unwrap();

    let worker: Vec<usize> = test.worker.runs().iter().map(|(len, _)| *len).collect();
    assert_eq!(worker, vec![600 * SECOND]);
}

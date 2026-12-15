//! DanyWhere: Whisper in Sharplight gets a recording of up to nine minutes
//! whole, where every other model gets pieces of 30 s at most
//! (`danywhere_core::decode_policy::PieceLimits::SHARPLIGHT_WHISPER`): in
//! DanyWhere's pieces Whisper left out a passage before the start of a
//! piece's text. The same in the helper and on a server, which runs Whisper
//! on Sharplight too.

use super::*;

/// The length of every run `runs` got, in samples.
fn lengths(runs: &RecordingRuns) -> Vec<usize> {
    runs.runs().iter().map(|(len, _)| *len).collect()
}

/// The helper holds Whisper large v3 turbo, by Whisper's setting.
fn whisper_in_the_helper() -> Setup {
    let test = setup_with(settings_with_switches(TURBO, false, true));
    test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
    test.manager.load_model(&id(TURBO)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    test
}

/// A server holds the model whose id begins with `prefix`, which it offers
/// under `offered_as`.
fn on_a_server(prefix: &str, offered_as: &str) -> WithServer {
    let with = with_server_and(settings_with_words(prefix));
    with.link.connected(vec![offered(offered_as, false, true)]);
    with.remote.answer_load(Ok(Loaded {
        provider: "server".to_string(),
        device: "a test server".to_string(),
        ..Default::default()
    }));
    with.test.manager.load_model(&id(prefix)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
    with
}

#[test]
fn whisper_in_the_helper_gets_a_long_recording_whole() {
    let test = whisper_in_the_helper();
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT_WHISPER);

    test.dictate(100).unwrap();

    assert_eq!(lengths(&test.runs), vec![100 * SECOND]);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn whisper_in_the_helper_gets_a_recording_past_nine_minutes_in_pieces_it_takes() {
    let test = whisper_in_the_helper();

    test.dictate(600).unwrap();

    let pieces = lengths(&test.runs);
    assert!(pieces.len() >= 2, "{pieces:?}");
    assert!(
        pieces.iter().all(|len| *len <= MAX_RUN_SAMPLES),
        "{pieces:?}"
    );
    assert_eq!(pieces.iter().sum::<usize>(), 600 * SECOND);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn whispers_pieces_fit_in_one_frame_of_the_helper() {
    assert!(PieceLimits::SHARPLIGHT_WHISPER.max_samples() <= MAX_RUN_SAMPLES);
}

#[test]
fn a_server_that_holds_whisper_gets_a_long_recording_whole_too() {
    let with = on_a_server(TURBO, "whisper-large-v3-turbo");
    assert_eq!(
        with.test.manager.piece_limits(),
        PieceLimits::SHARPLIGHT_WHISPER
    );

    with.test.dictate(100).unwrap();

    assert_eq!(lengths(&with.remote), vec![100 * SECOND]);
    assert!(with.test.runs.runs().is_empty());
}

#[test]
fn a_server_that_holds_another_model_keeps_its_pieces_of_30_s() {
    let with = on_a_server(ULTRA, "parakeet-ultra");
    assert_eq!(with.test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

    with.test.dictate(100).unwrap();

    let pieces = lengths(&with.remote);
    assert!(pieces.len() >= 4, "{pieces:?}");
    assert!(pieces.iter().all(|len| *len <= 480_000), "{pieces:?}");
    assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
}

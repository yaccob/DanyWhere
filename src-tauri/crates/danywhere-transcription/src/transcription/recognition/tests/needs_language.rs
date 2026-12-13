//! DanyWhere: a model that finds the language itself, held by a server
//! whose map says it is to be told the language
//! (`danywhere_core::recognition::Loaded::needs_language`): with Auto and
//! the spoken languages, the run that goes to the server says the language
//! wherever the app can say it.

use super::*;

/// Dictations with Whisper large v3 turbo, which finds the language itself,
/// with Auto and `spoken` as the spoken languages, and a server's
/// recognition; no server is set yet.
fn whisper_with_auto(spoken: &[&str]) -> WithServer {
    let mut settings = settings(false);
    settings.selected_model = id(TURBO);
    settings.selected_language = "auto".to_string();
    settings.spoken_languages = spoken.iter().map(|code| code.to_string()).collect();
    with_server_and(settings)
}

/// A session is open with a server that writes text with Whisper large v3
/// turbo, and answers its load as `needs_language` says.
fn server_holds_whisper(with: &WithServer, needs_language: bool) {
    with.link
        .connected(vec![offered("whisper-large-v3-turbo", false, true)]);
    with.remote.answer_load(Ok(Loaded {
        provider: "server".to_string(),
        device: "a test server".to_string(),
        needs_language,
        ..Default::default()
    }));
    with.test.manager.load_model(&id(TURBO)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));
}

/// The language of every run the server got.
fn languages_sent(with: &WithServer) -> Vec<Option<String>> {
    with.remote
        .runs()
        .into_iter()
        .map(|(_, request)| request.language)
        .collect()
}

#[test]
fn a_model_the_server_wants_told_gets_the_one_spoken_language() {
    let with = whisper_with_auto(&["de"]);
    server_holds_whisper(&with, true);
    with.test.dictate(2).unwrap();
    assert_eq!(languages_sent(&with), vec![Some("de".to_string())]);
}

#[test]
fn a_model_the_server_doesnt_mark_keeps_its_own_detection() {
    let with = whisper_with_auto(&["de"]);
    server_holds_whisper(&with, false);
    with.test.dictate(2).unwrap();
    assert_eq!(languages_sent(&with), vec![None]);
}

#[test]
fn between_several_languages_without_the_detector_the_model_still_finds_it() {
    // No detector is on disk here: the first spoken language is not forced
    // on a model that finds the language itself.
    let with = whisper_with_auto(&["de", "en"]);
    server_holds_whisper(&with, true);
    with.test.dictate(2).unwrap();
    assert_eq!(languages_sent(&with), vec![None]);
}

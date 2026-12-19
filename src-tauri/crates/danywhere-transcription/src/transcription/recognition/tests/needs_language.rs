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
    let mut settings = settings();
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

// What the picker and the tray show is what the run does: the language
// the server is told, where it is told one.

use crate::language_detection::policy::AutoUnavailableReason;
use crate::language_detection::LanguageStatus;
use danywhere_core::speech_model_map::SpeechModelMap;

/// The settings of [`whisper_with_auto`], for the picker's question.
fn auto_with(spoken: &[&str]) -> AppSettings {
    let mut settings = settings();
    settings.selected_model = id(TURBO);
    settings.selected_language = "auto".to_string();
    settings.spoken_languages = spoken.iter().map(|code| code.to_string()).collect();
    settings
}

/// A Sharplight server's map that lists Whisper large v3 turbo for whole
/// recordings, marked as needing its language told where `needs_language`.
fn map_with_whisper(needs_language: bool) -> SpeechModelMap {
    let catalog_id = danywhere_core::catalog::catalog_id(&id(TURBO)).expect("a catalog model");
    SpeechModelMap::parse(
        format!(
            r#"{{"format": 1,
              "models": {{"whisper-large-v3-turbo": {{"catalog_id": "{catalog_id}",
                "whole": true, "needs_language": {needs_language}}}}},
              "default": {{"whole": ["whisper-large-v3-turbo"]}}}}"#
        )
        .as_bytes(),
    )
    .expect("a map")
}

/// The language the server is told, as the picker says it.
fn told(language: &str) -> LanguageStatus {
    LanguageStatus::AutoUnavailable {
        language: language.to_string(),
        reason: AutoUnavailableReason::ServerTellsLanguage,
    }
}

#[test]
fn the_picker_says_the_language_the_server_holding_the_model_is_told() {
    let with = whisper_with_auto(&["zh"]);
    server_holds_whisper(&with, true);
    assert_eq!(
        with.test
            .manager
            .language_status(&auto_with(&["zh"]), &id(TURBO)),
        told("zh")
    );
    with.test.dictate(2).unwrap();
    assert_eq!(languages_sent(&with), vec![Some("zh".to_string())]);
}

#[test]
fn the_picker_says_the_language_before_the_server_holds_the_model() {
    // Nothing is loaded yet: the server's map says what its load will say.
    let with = whisper_with_auto(&["zh"]);
    with.link
        .connected(vec![offered("whisper-large-v3-turbo", false, true)]);
    with.link.with_map(map_with_whisper(true));
    assert_eq!(
        with.test
            .manager
            .language_status(&auto_with(&["zh"]), &id(TURBO)),
        told("zh")
    );
}

#[test]
fn the_picker_keeps_auto_where_the_model_finds_the_language_itself() {
    let spoken = ["zh"];
    // A server whose map doesn't mark the model.
    let unmarked = whisper_with_auto(&spoken);
    unmarked
        .link
        .connected(vec![offered("whisper-large-v3-turbo", false, true)]);
    unmarked.link.with_map(map_with_whisper(false));
    assert_eq!(
        unmarked
            .test
            .manager
            .language_status(&auto_with(&spoken), &id(TURBO)),
        LanguageStatus::Auto
    );
    // A server that marks it, while it isn't reached: this computer runs
    // the model and tells it nothing.
    let away = whisper_with_auto(&spoken);
    away.link.with_map(map_with_whisper(true));
    away.link.set();
    assert_eq!(
        away.test
            .manager
            .language_status(&auto_with(&spoken), &id(TURBO)),
        LanguageStatus::Auto
    );
    // Several languages, without the detector: the model's own detection.
    let several = whisper_with_auto(&["zh", "en"]);
    server_holds_whisper(&several, true);
    assert_eq!(
        several
            .test
            .manager
            .language_status(&auto_with(&["zh", "en"]), &id(TURBO)),
        LanguageStatus::Auto
    );
    // A language chosen is the language chosen.
    let chosen = whisper_with_auto(&spoken);
    server_holds_whisper(&chosen, true);
    let mut french = auto_with(&spoken);
    french.selected_language = "fr".to_string();
    assert_eq!(
        chosen.test.manager.language_status(&french, &id(TURBO)),
        LanguageStatus::Selected {
            language: "fr".to_string()
        }
    );
}

//! DanyWhere: a dictation's language on its way to post-processing (user,
//! 2026-12-04, pilot question 1, answer a): the language the speech
//! recognition named for the dictation goes along, so that a local model
//! may get the factory prompt in it (`local_models::prompt_choice`). Fakes
//! as in the other flow tests, real post-processing against a local server.

use super::*;
use danywhere_core::language_decision::{LanguageDecision, LanguageSource};

fn heard_in(language: Option<&str>) -> Script {
    Script {
        language: language.map(|language| LanguageDecision {
            language: Some(language.to_string()),
            source: LanguageSource::Detected,
        }),
        ..Script::default()
    }
}

#[test]
fn post_processing_goes_with_the_language_the_dictation_was_heard_in() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(heard_in(Some("es")));
    finish(
        &ports,
        snapshot_of(post_process_settings(&url), None, post_processing()),
    );
    requests.recv_timeout(Duration::from_secs(5)).unwrap();
    let events = ports.take_events();
    assert!(
        events.contains(&Event::DictationLanguage("es".to_string())),
        "{events:?}"
    );
    // History keeps the language too, as before.
    assert_eq!(ports.entries()[0].language.as_deref(), Some("es"));
}

/// The model decided on its own and named none: no language goes along.
#[test]
fn without_a_named_language_none_goes_along() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(heard_in(None));
    finish(
        &ports,
        snapshot_of(post_process_settings(&url), None, post_processing()),
    );
    requests.recv_timeout(Duration::from_secs(5)).unwrap();
    let events = ports.take_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::DictationLanguage(_))),
        "{events:?}"
    );
}

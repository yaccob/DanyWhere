//! DanyWhere: an answer that is only the spoken instruction itself, beside
//! a dictated text, never goes in in the text's place (`reply_check`,
//! rule 6): the text goes in as heard, with the notice of a failed
//! post-processing. The way through a DanyWhere server is in
//! `actions/tests/through_server.rs`.

use super::{post_process_settings, process_with_instruction, serve_once, structured_settings};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::settings::AppSettings;

/// What the speech model wrote of the noise after the instruction's key.
pub(super) const HEARD: &str = "Chaude Contemporá";
/// An invented dictation of two sentences.
pub(super) const TWO_SENTENCES: &str =
    "Der Zug nach Linz fährt um acht Uhr ab. Bitte sei zehn Minuten vorher am Bahnsteig.";

/// A provider's answer whose content is `content`.
fn completion_of(content: &str) -> &'static str {
    let body = serde_json::json!({ "choices": [{ "message": { "content": content } }] });
    Box::leak(body.to_string().into_boxed_str())
}

#[test]
fn the_profiles_provider_answering_with_the_instruction_leaves_the_text_as_heard() {
    let structured = serde_json::json!({ "parts": [HEARD] }).to_string();
    for (name, settings, content) in [
        (
            "with the schema",
            structured_settings as fn(&str) -> AppSettings,
            structured.as_str(),
        ),
        ("as one message", post_process_settings, HEARD),
    ] {
        let url = serve_once(completion_of(content));
        let settings = settings(&url);
        let (processed, _) =
            process_with_instruction(&settings, TWO_SENTENCES, Some(HEARD), true, None);
        assert_eq!(processed.final_text, TWO_SENTENCES, "{name}");
        assert_eq!(processed.post_processed_text, None, "{name}");
        assert_eq!(
            processed.post_process_failure,
            Some(PostProcessFailure::new(
                &settings,
                FailureReason::ImplausibleReply
            )),
            "{name}"
        );
    }
}

#[test]
fn a_text_that_holds_the_instruction_as_a_sentence_takes_the_answer() {
    const HOLDS: &str = "Wie heißt das Café? Chaude Contemporá.";
    let url = serve_once(completion_of(HEARD));
    let settings = post_process_settings(&url);
    let (processed, _) = process_with_instruction(&settings, HOLDS, Some(HEARD), true, None);
    assert_eq!(processed.final_text, HEARD);
    assert_eq!(processed.post_process_failure, None);
}

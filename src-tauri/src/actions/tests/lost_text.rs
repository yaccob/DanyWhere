use super::{process_with_instruction, selection_block, serve_once, structured_settings, CURT};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::prompt_frame::SelectionUse;

// DanyWhere: no text may be lost (`llm_request::read_answer`): an answer
// whose list doesn't fit the request fails the post-processing, the text
// goes in as it was, with the notice of a failed post-processing, and
// History keeps what came back (`FailedRequest::answer`).

/// A provider's answer whose content is `content`.
fn completion_of(content: &str) -> &'static str {
    let body = serde_json::json!({ "choices": [{ "message": { "content": content } }] });
    Box::leak(body.to_string().into_boxed_str())
}

#[test]
fn an_answer_that_would_lose_text_inserts_the_text_as_it_was_and_history_keeps_it() {
    const SAID_TOO: &str = "und mach beides höflicher";
    let rework = || selection_block(SelectionUse::Rework, CURT);
    for (name, text, said, block, content, reason) in [
        (
            "no list",
            "hallo welt",
            None,
            None,
            "Hallo Welt.",
            FailureReason::ImplausibleReply,
        ),
        (
            "an empty list",
            "hallo welt",
            None,
            None,
            r#"{"parts":[]}"#,
            FailureReason::EmptyReply,
        ),
        (
            "the wrong count",
            "hallo welt",
            None,
            None,
            r#"{"parts":["Hallo.","Welt."]}"#,
            FailureReason::ImplausibleReply,
        ),
        (
            "an empty entry where the part had words",
            "und noch das",
            Some(SAID_TOO),
            Some(rework()),
            r#"{"parts":["Und noch das, bitte.",""]}"#,
            FailureReason::ImplausibleReply,
        ),
    ] {
        let url = serve_once(completion_of(content));
        let settings = structured_settings(&url);
        let (processed, _) = process_with_instruction(&settings, text, said, true, block);
        assert_eq!(processed.final_text, text, "{name}");
        assert_eq!(processed.post_processed_text, None, "{name}");
        assert_eq!(
            processed.post_process_failure,
            Some(PostProcessFailure::new(&settings, reason)),
            "{name}"
        );
        let kept = processed.post_process_sent.expect("what was sent");
        assert_eq!(kept.answer.as_deref(), Some(content), "{name}");
        assert!(!format!("{kept:?}").contains(content), "{name}");
    }
    // An answer that fits keeps nothing of the kind.
    let url = serve_once(completion_of(r#"{"parts":["Hallo Welt."]}"#));
    let (processed, _) =
        process_with_instruction(&structured_settings(&url), "hallo welt", None, true, None);
    assert_eq!(processed.final_text, "Hallo Welt.");
    assert_eq!(processed.post_process_sent, None);
}

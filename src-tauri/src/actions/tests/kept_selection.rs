// DanyWhere: an old History entry's kept selection, sent by its redo as
// the last piece: checked against, named in the step.
use super::{
    piece_block, post_process_settings, process_with, process_with_instruction, serve_once,
    AppSettings, COFFEE, CURT, POLISHED,
};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};

/// The block a redo builds for an entry that kept the selection `text`
/// from Mail, for a request with `transcript` and `instruction`
/// (`collected_context::context_found_with_pieces`), without History.
pub(super) fn kept_selection_block(
    text: &str,
    transcript: &str,
    instruction: Option<&str>,
) -> danywhere_core::dictation_context::ContextBlock {
    let query = danywhere_core::dictation_context::ContextQuery {
        kept_selection: Some(danywhere_core::collected_context::ContextPiece {
            text: text.to_string(),
            app: Some("Mail".to_string()),
        }),
        ..Default::default()
    };
    danywhere_core::collected_context::context_found_with_pieces(
        None,
        &AppSettings::default(),
        "",
        &query,
        transcript,
        instruction,
    )
    .block
    .expect("the selection's block")
}

#[test]
fn a_rework_of_a_kept_selection_is_checked_against_it() {
    // Nemotron's "..." for "mach das höflicher" (B5): no text, as the
    // selection an old entry kept has words to make one from.
    let url = serve_once(r#"{"choices":[{"message":{"content":"..."}}]}"#);
    let settings = post_process_settings(&url);
    let instruction = Some("mach das höflicher");
    let (processed, _) = process_with_instruction(
        &settings,
        "",
        instruction,
        true,
        Some(kept_selection_block(CURT, "", instruction)),
    );
    assert_eq!(processed.final_text, "");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::new(
            &settings,
            FailureReason::ImplausibleReply
        ))
    );
    // The reworked text.
    let url = serve_once(
        r#"{"choices":[{"message":{"content":"Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"}}]}"#,
    );
    let (processed, _) = process_with_instruction(
        &post_process_settings(&url),
        "",
        instruction,
        true,
        Some(kept_selection_block(CURT, "", instruction)),
    );
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(
        processed.final_text,
        "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"
    );
}

/// History's step names the selection an old entry kept where its redo
/// sent it, and what for: reworked by an instruction alone, else context
/// (`history/sent.ts` then leaves the dictation out of "Sent" for a
/// rework and adds the selected text). Where nothing went, none.
#[test]
fn the_step_of_a_redo_names_the_kept_selection_it_sent() {
    use danywhere_core::text_selection::SelectionUse;
    let instruction = Some("mach das höflicher");
    let url = serve_once(
        r#"{"choices":[{"message":{"content":"Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"}}]}"#,
    );
    let (processed, _) = process_with_instruction(
        &post_process_settings(&url),
        "",
        instruction,
        true,
        Some(kept_selection_block(CURT, "", instruction)),
    );
    assert_eq!(
        processed.post_process_details.selection,
        Some(SelectionUse::Rework)
    );
    let url = serve_once(r#"{"choices":[{"message":{"content":"Ja, Donnerstag passt mir."}}]}"#);
    let (processed, _) = process_with(
        &post_process_settings(&url),
        "ja Donnerstag passt mir",
        true,
        Some(kept_selection_block(
            COFFEE,
            "ja Donnerstag passt mir",
            None,
        )),
    );
    assert_eq!(processed.final_text, "Ja, Donnerstag passt mir.");
    assert_eq!(
        processed.post_process_details.selection,
        Some(SelectionUse::Context)
    );
    // A dictation of today, with an ordinary piece: none.
    let url = serve_once(POLISHED);
    let (processed, _) = process_with(
        &post_process_settings(&url),
        "ja Donnerstag passt mir",
        true,
        Some(piece_block(Some("Mail"), COFFEE)),
    );
    assert_eq!(processed.post_process_details.selection, None);
}

/// An answer that is only the spoken instruction never takes the place of
/// the selection an old entry kept, with the schema and as one message
/// (`reply_check`, rule 6); where the selection holds the instruction as
/// a sentence, it may be the result.
#[test]
fn an_answer_that_is_the_instruction_leaves_a_kept_selection_alone() {
    use super::command_echo::{HEARD, TWO_SENTENCES};
    use super::structured_settings;
    let structured = serde_json::json!({ "parts": [HEARD] }).to_string();
    let one_message = serde_json::json!({ "choices": [{ "message": { "content": HEARD } }] });
    let with_schema = serde_json::json!({ "choices": [{ "message": { "content": structured } }] });
    for (name, settings, body) in [
        (
            "with the schema",
            structured_settings as fn(&str) -> AppSettings,
            with_schema.to_string(),
        ),
        (
            "as one message",
            post_process_settings,
            one_message.to_string(),
        ),
    ] {
        let url = serve_once(Box::leak(body.into_boxed_str()));
        let settings = settings(&url);
        let (processed, _) = process_with_instruction(
            &settings,
            "",
            Some(HEARD),
            true,
            Some(kept_selection_block(TWO_SENTENCES, "", Some(HEARD))),
        );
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
    const HOLDS: &str = "Wie heißt das Café? Chaude Contemporá.";
    let url = serve_once(Box::leak(one_message.to_string().into_boxed_str()));
    let (processed, _) = process_with_instruction(
        &post_process_settings(&url),
        "",
        Some(HEARD),
        true,
        Some(kept_selection_block(HOLDS, "", Some(HEARD))),
    );
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(processed.final_text, HEARD);
}

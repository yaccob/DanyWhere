use super::*;

#[test]
fn a_kept_selection_is_the_last_piece_of_the_context() {
    let block = piece_block(Some("Mail \"Büro\""), COFFEE);
    for structured in [true, false] {
        let messages = sent_messages(
            "Fix the grammar.",
            structured,
            "ja Donnerstag passt mir",
            Some(&block),
        );
        assert_eq!(
            messages,
            fixed_messages(
                "Fix the grammar.",
                structured,
                "ja Donnerstag passt mir",
                None,
                Some(&block)
            )
        );
        let sent = &messages.last().unwrap().1;
        assert_in_order(
            sent,
            &[
                "name=\"text\"",
                "ja Donnerstag passt mir",
                "name=\"context\"",
                &format!("<piece number=\"1\" from=\"Mail &quot;Büro&quot;\">\n{COFFEE}\n</piece>"),
            ],
        );
        assert_eq!(sent.matches(COFFEE).count(), 1, "{sent}");
        assert!(!sent.contains("kind=\"selected\""), "{sent}");
        for (_, content) in &messages {
            assert!(!content.contains("selected_text"), "{content}");
        }
    }
}

/// An instruction alone of an entry whose instruction reworked its
/// selection works on it as on any collected piece: no part of the text,
/// the piece in the context.
#[test]
fn an_instruction_alone_works_on_a_kept_selection_as_a_piece() {
    let block = piece_block(Some("Mail"), CURT);
    for structured in [true, false] {
        let messages = sent_messages_with(
            "Fix the grammar.",
            structured,
            "",
            Some("mach das höflicher"),
            Some(&block),
        );
        assert_eq!(
            messages,
            fixed_messages(
                "Fix the grammar.",
                structured,
                "",
                Some("mach das höflicher"),
                Some(&block)
            )
        );
        let sent = &messages.last().unwrap().1;
        assert!(
            sent.contains(&format!(
                "<piece number=\"1\" from=\"Mail\">\n{CURT}\n</piece>"
            )),
            "{sent}"
        );
        assert!(!sent.contains("kind=\"selected\""), "{sent}");
        assert!(!sent.contains("kind=\"spoken\""), "{sent}");
        for (_, content) in &messages {
            assert!(!content.contains("selected_text"), "{content}");
        }
    }
}

#[test]
fn a_prompt_with_output_gets_a_kept_selection_as_a_piece_after_its_transcript() {
    let block = piece_block(None, COFFEE);
    let pieces = format!(
        "<collected_context>\n<piece number=\"1\">\n{COFFEE}\n</piece>\n</collected_context>"
    );
    let messages = sent_messages(
        "Clean: ${output}",
        true,
        "ja Donnerstag passt mir",
        Some(&block),
    );
    assert_eq!(
        messages[1],
        message("user", &format!("ja Donnerstag passt mir\n\n{pieces}"))
    );
    let messages = sent_messages(
        "Clean: ${output}",
        false,
        "ja Donnerstag passt mir",
        Some(&block),
    );
    assert!(
        messages[0]
            .1
            .starts_with(&format!("Clean: ja Donnerstag passt mir\n\n{pieces}")),
        "{messages:?}"
    );
    for (_, content) in &messages {
        assert!(!content.contains("selected_text"), "{content}");
    }
}

#[test]
fn a_skipped_post_processing_sends_no_piece() {
    let block = || Some(piece_block(Some("Mail"), COFFEE));
    // Nothing heard, nothing spoken.
    let (processed, asked) = process_with(&post_process_settings(NOWHERE), "  ", true, block());
    assert!(asked.is_empty());
    assert!(processed.pieces_sent.is_empty());
    // Not asked to post-process.
    let (processed, asked) = process_with(&post_process_settings(NOWHERE), "hallo", false, block());
    assert!(asked.is_empty());
    assert!(processed.pieces_sent.is_empty());
    // Not set up: nothing leaves the computer.
    let mut not_set_up = post_process_settings(NOWHERE);
    not_set_up.post_process_setup.finished = false;
    not_set_up.post_process_api_keys.clear();
    let (processed, asked) = process_with(&not_set_up, "hallo", true, block());
    assert!(asked.is_empty(), "{asked:?}");
    assert!(processed.post_process_failure.is_some());
    assert!(processed.pieces_sent.is_empty());
}

#[test]
fn an_instruction_alone_on_a_kept_selection_inserts_its_result() {
    let url = serve_once(
        r#"{"choices":[{"message":{"content":"Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"}}]}"#,
    );
    let block = piece_block(Some("Mail"), CURT);
    let (processed, _) = process_with_instruction(
        &post_process_settings(&url),
        "",
        Some("mach das höflicher"),
        true,
        Some(block.clone()),
    );
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(
        processed.final_text,
        "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"
    );
    assert_eq!(processed.pieces_sent, block.pieces);
}

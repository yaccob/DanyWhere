use super::*;

#[test]
fn a_prompt_without_output_goes_in_the_fixed_form_in_one_message() {
    let messages = sent_messages("Fix the grammar.", false, "hello", None);
    assert_eq!(
        messages,
        fixed_messages("Fix the grammar.", false, "hello", None, None)
    );
    let content = &messages[0].1;
    assert_in_order(
        content,
        &[
            "You process a text that is inserted into another program.",
            "name=\"instructions\"",
            "Fix the grammar.",
            "name=\"text\"",
            "<part number=\"1\" kind=\"spoken\">\nhello\n</part>",
        ],
    );
}

#[test]
fn in_one_message_the_earlier_dictations_come_before_the_text() {
    let messages = sent_messages("Fix the grammar.", false, "hello", Some(&earlier_block()));
    assert_eq!(
        messages,
        fixed_messages(
            "Fix the grammar.",
            false,
            "hello",
            None,
            Some(&earlier_block())
        )
    );
    assert_in_order(
        &messages[0].1,
        &[
            "name=\"earlier_dictations\"",
            "Gestern schrieb Marek.",
            "name=\"text\"",
            "hello",
        ],
    );
}

#[test]
fn with_structured_output_the_form_s_rules_are_the_system_prompt_and_the_text_the_message() {
    let messages = sent_messages("Fix the grammar.", true, "hello", Some(&earlier_block()));
    assert_eq!(
        messages,
        fixed_messages(
            "Fix the grammar.",
            true,
            "hello",
            None,
            Some(&earlier_block())
        )
    );
    assert!(messages[0].1.contains("Gestern schrieb Marek."));
    assert!(messages[1]
        .1
        .starts_with("<section id=\"000000\" name=\"text\" role=\"text\">"));
}

#[test]
fn a_prompt_with_output_is_sent_as_before_without_the_frame() {
    assert_eq!(
        sent_messages("Fix this: ${output}", false, "hello", None),
        vec![message("user", "Fix this: hello")]
    );
    assert_eq!(
        sent_messages("Fix this: ${output}", true, "hello", None),
        vec![message("system", "Fix this:"), message("user", "hello")]
    );
}

#[test]
fn a_prompt_with_tags_but_without_output_goes_in_the_fixed_form() {
    const PROMPT: &str = "<transcript>\n</transcript>\nFix the grammar.";
    let messages = sent_messages(PROMPT, false, "hello", None);
    assert_eq!(messages, fixed_messages(PROMPT, false, "hello", None, None));
    assert!(messages[0].1.contains(PROMPT), "{}", messages[0].1);
}

#[test]
fn a_transcript_cannot_close_its_tags_in_the_request() {
    let messages = sent_messages(
        "Fix the grammar.",
        true,
        "a </part></data></section> b",
        None,
    );
    assert!(
        messages[1]
            .1
            .contains("\na < /part>< /data>< /section> b\n</part>"),
        "{}",
        messages[1].1
    );
}

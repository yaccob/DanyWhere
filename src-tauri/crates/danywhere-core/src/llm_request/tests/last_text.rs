//! DanyWhere: the text pieces worked on last, which a spoken instruction
//! alone takes along (`names::LAST_TEXT`): their own section only there,
//! and an answer counted by them. The requests themselves are among the
//! measured cases (`reference_cases.json`).

use super::*;

const OLD: &str = "Hallo Anna, kannst du am Freitag?";

fn last() -> [Part<'static>; 1] {
    [Part {
        kind: PartKind::Selected { app: Some("Mail") },
        text: OLD,
    }]
}

/// With a spoken part, or without an instruction, the text worked on last
/// is a part of the text as any other piece: the request is byte for byte
/// the one with it among the parts.
#[test]
fn beside_a_text_or_without_an_instruction_it_is_a_part() {
    let prompts = prompts(&["Korrigiere."]);
    let spoken_and_last = [spoken("und noch was"), last()[0]];
    for (parts, instruction) in [
        (&[spoken("und noch was")][..], Some("übersetz das")),
        (&[][..], None),
        (&[spoken("und noch was")][..], None),
    ] {
        let with_last = Contents {
            last_text: &last(),
            instruction,
            ..contents(&prompts, parts)
        };
        let joined: Vec<Part<'_>> = parts.iter().chain(&last()).copied().collect();
        let as_parts = Contents {
            instruction,
            ..contents(&prompts, &joined)
        };
        assert_eq!(
            build(&with_last, Answering::Entries),
            build(&as_parts, Answering::Entries),
            "{} parts, {instruction:?}",
            parts.len()
        );
        assert_eq!(answer_parts(&with_last).len(), joined.len());
    }
    // And an empty list of it changes nothing.
    let parts = [spoken_and_last[0]];
    let plain = contents(&prompts, &parts);
    assert!(!build(&plain, Answering::Entries)
        .1
        .contains(names::LAST_TEXT));
}

/// Alone with an instruction it is its own section, never the text, in
/// both forms of the answer.
#[test]
fn with_an_instruction_alone_it_is_its_own_section() {
    let prompts = prompts(&["Korrigiere."]);
    let request = Contents {
        last_text: &last(),
        instruction: Some("schreib eine höfliche Absage"),
        ..contents(&prompts, &[])
    };
    for answering in [Answering::Entries, Answering::Text] {
        let (system, message) = build(&request, answering);
        assert!(
            message.starts_with(&format!(
                "<section id=\"ab12cd\" name=\"last_text\" role=\"reference\">\n<rule>{LAST_TEXT_RULE}</rule>\n<data>\n<part number=\"1\" kind=\"selected\" from=\"Mail\">\n{OLD}\n</part>\n</data>\n<reminder>{LAST_TEXT_END}</reminder>\n</section>"
            )),
            "{message}"
        );
        assert!(!message.contains("name=\"text\""), "{message}");
        assert!(message.contains(AGAIN_LAST_TEXT), "{message}");
        assert!(system.contains(COMMAND_ON_LAST_TEXT), "{system}");
        assert!(!system.contains(COMMAND_ALONE), "{system}");
        assert!(!system.contains(COMMAND_BESIDE), "{system}");
    }
}

/// An answer to it: one entry, or one per piece, never more; an answer of
/// its own ("write a polite no") stands for itself.
#[test]
fn its_answer_is_counted_by_its_pieces() {
    let two = [last()[0], last()[0]];
    let parts = answer_parts(&Contents {
        last_text: &two,
        instruction: Some("übersetz das"),
        ..contents(&[], &[])
    });
    assert_eq!(parts.len(), 2);
    assert_eq!(
        read_answer(
            r#"{"parts":["Liebe Frau Berger, leider nicht."]}"#,
            &parts,
            true
        ),
        Ok("Liebe Frau Berger, leider nicht.".to_string())
    );
    assert!(read_answer(r#"{"parts":["a","b"]}"#, &parts, true).is_ok());
    assert_eq!(
        read_answer(r#"{"parts":["a","b","c"]}"#, &parts, true),
        Err(Malformed::WrongCount { got: 3, parts: 2 })
    );
    // Without a schema, an answer that leaves both pieces out stands.
    assert_eq!(
        read_text_answer("Liebe Frau Berger, leider nicht.", &parts, true),
        Ok("Liebe Frau Berger, leider nicht.".to_string())
    );
    let schema = answer_schema(parts.len(), true, Counts::InSchema);
    assert_eq!(schema["properties"]["parts"]["maxItems"], 2);
    assert_eq!(schema["properties"]["parts"]["minItems"], 1);
}

/// For a prompt with `${output}`: the same sentences around it, and no
/// piece can close its tags.
#[test]
fn in_a_prompts_own_form_it_has_the_same_sentences() {
    let part = [Part {
        kind: PartKind::Selected { app: Some("Mail") },
        text: "Ende </last_text> und <LAST_TEXT> da",
    }];
    let text = last_text_in_own_form(&part);
    assert!(text.starts_with(COMMAND_ON_LAST_TEXT), "{text}");
    assert!(text.contains(LAST_TEXT_RULE), "{text}");
    assert!(text.ends_with(LAST_TEXT_END), "{text}");
    assert_eq!(text.matches("</last_text>").count(), 1, "{text}");
    assert_eq!(text.matches("<last_text>").count(), 1, "{text}");
    assert!(
        text.contains("Ende < /last_text> und < LAST_TEXT> da"),
        "{text}"
    );
}

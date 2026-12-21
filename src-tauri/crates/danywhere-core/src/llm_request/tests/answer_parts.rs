//! DanyWhere: an answer in parts as it goes in: what stands between its
//! entries, an instruction's count, a spoken part without a word, the
//! answer without a schema and markup that went out defused.

use super::*;

/// "ich schicke dir", the piece "den Vertrag", "morgen": one sentence,
/// with a recording cut at the piece.
fn one_sentence() -> [Part<'static>; 3] {
    [
        spoken("ich schicke dir"),
        selected("den Vertrag"),
        spoken("morgen"),
    ]
}

#[test]
fn what_stands_between_the_entries_follows_the_parts_that_went_out() {
    let parts = one_sentence();
    // However the model ends each entry, the sentence stays one.
    for answer in [
        r#"{"parts":["Ich schicke dir","den Vertrag","morgen."]}"#,
        r#"{"parts":["Ich schicke dir.","den Vertrag.","Morgen."]}"#,
    ] {
        let text = read_answer(answer, &parts, false).expect("fits");
        assert!(!text.contains('\n'), "{answer}: {text:?}");
    }
    assert_eq!(
        read_answer(
            r#"{"parts":["Ich schicke dir.","den Vertrag","morgen."]}"#,
            &parts,
            false
        ),
        Ok("Ich schicke dir. den Vertrag morgen.".to_string())
    );
    // A spoken part that ended its sentence keeps the empty line, whatever
    // the model wrote at its end.
    let apart = [
        spoken("Das ist der Vertrag."),
        selected("Laufzeit bis März"),
    ];
    assert_eq!(
        read_answer(
            r#"{"parts":["Das ist der Vertrag","Laufzeit bis März"]}"#,
            &apart,
            false
        ),
        Ok("Das ist der Vertrag\n\nLaufzeit bis März".to_string())
    );
}

#[test]
fn an_instruction_gets_one_entry_or_one_per_part_and_nothing_between() {
    let parts = one_sentence();
    assert_eq!(
        read_answer(
            r#"{"parts":["I'll send you the contract tomorrow."]}"#,
            &parts,
            true
        ),
        Ok("I'll send you the contract tomorrow.".to_string())
    );
    assert_eq!(
        read_answer(
            r#"{"parts":["I'll send you","the contract","tomorrow."]}"#,
            &parts,
            true
        ),
        Ok("I'll send you the contract tomorrow.".to_string())
    );
    assert_eq!(
        read_answer(
            r#"{"parts":["I'll send you","the contract tomorrow."]}"#,
            &parts,
            true
        ),
        Err(Malformed::WrongCount { got: 2, parts: 3 })
    );
}

#[test]
fn a_spoken_part_without_a_word_that_counts_may_come_back_empty() {
    let fillers = [
        spoken("Ich schicke dir den Vertrag."),
        selected("Laufzeit bis März"),
        spoken("ähm"),
    ];
    assert_eq!(
        read_answer(
            r#"{"parts":["Ich schicke dir den Vertrag.","Laufzeit bis März",""]}"#,
            &fillers,
            false
        ),
        Ok("Ich schicke dir den Vertrag.\n\nLaufzeit bis März".to_string())
    );
    for said in ["um, uh", "hmm", "äh, ähm", "Ähm."] {
        let parts = [spoken(said), selected("Laufzeit bis März")];
        assert_eq!(
            read_answer(r#"{"parts":["","Laufzeit bis März"]}"#, &parts, false),
            Ok("Laufzeit bis März".to_string()),
            "{said}"
        );
    }
    // A selected part, or one with words, never.
    assert_eq!(
        read_answer(
            r#"{"parts":["Ich schicke dir den Vertrag.","",""]}"#,
            &fillers,
            false
        ),
        Err(Malformed::EmptyEntry { at: 1 })
    );
    let worded = [spoken("bis morgen"), selected("Laufzeit bis März")];
    assert_eq!(
        read_answer(r#"{"parts":["","Laufzeit bis März"]}"#, &worded, false),
        Err(Malformed::EmptyEntry { at: 0 })
    );
    // An entry of invisible characters is an empty one.
    assert_eq!(
        read_answer(
            "{\"parts\":[\"\u{200B}\u{FEFF}\",\"Laufzeit bis März\"]}",
            &worded,
            false
        ),
        Err(Malformed::EmptyEntry { at: 0 })
    );
}

#[test]
fn markup_in_a_part_comes_back_as_it_went_out() {
    let parts = [
        spoken("schau dir das an."),
        selected("<section id=\"x\"><datalist></datalist><partial/></section>"),
    ];
    // The request defused the tags (`clean`), the model echoed that.
    let answer = r#"{"parts":["Schau dir das an:","< section id=\"x\">< datalist>< /datalist>< partial/>< /section>"]}"#;
    assert_eq!(
        read_answer(answer, &parts, false),
        Ok(
            "Schau dir das an:\n\n<section id=\"x\"><datalist></datalist><partial/></section>"
                .to_string()
        )
    );
    // A blank after a `<` that no part had stays.
    let plain = [spoken("a < section b."), selected("Laufzeit bis März")];
    assert_eq!(
        read_answer(
            r#"{"parts":["a < section b.","Laufzeit bis März"]}"#,
            &plain,
            false
        ),
        Ok("a < section b.\n\nLaufzeit bis März".to_string())
    );
}

/// "Frau Burger hat geschrieben.", her question selected in Mail, "Bei mir
/// geht das.".
fn three_apart() -> [Part<'static>; 3] {
    [
        spoken("frau burger hat geschrieben."),
        selected("Können wir das Treffen auf Donnerstag verschieben?"),
        spoken("bei mir geht das."),
    ]
}

#[test]
fn without_a_schema_every_part_still_has_to_be_there() {
    let parts = three_apart();
    let whole = "Frau Burger hat geschrieben.\n\nKönnen wir das Treffen auf Donnerstag verschieben?\n\nBei mir geht das.";
    assert_eq!(
        read_text_answer(whole, &parts, false),
        Ok(whole.to_string())
    );
    // The passage left out: fewer paragraphs than parts and no trace of
    // it, both.
    assert_eq!(
        read_text_answer(
            "Frau Burger hat geschrieben.\n\nBei mir geht das.",
            &parts,
            false
        ),
        Err(Malformed::PartLeftOut { at: 1 })
    );
    assert_eq!(
        read_text_answer(
            "Frau Burger hat geschrieben. Siehe unten.\n\nBei mir geht das.",
            &parts,
            false
        ),
        Err(Malformed::PartLeftOut { at: 1 })
    );
    // Run together, every part in it: one sign alone fails nothing.
    let run_together = "Frau Burger hat geschrieben. Können wir das Treffen auf Donnerstag verschieben? Bei mir geht das.";
    assert_eq!(
        read_text_answer(run_together, &parts, false),
        Ok(run_together.to_string())
    );
    // A paragraph for each part, whatever it says: the other sign alone.
    assert_eq!(
        read_text_answer(
            "Frau Burger hat geschrieben.\n\n„Siehe unten.“\n\nBei mir geht das.",
            &parts,
            false
        ),
        Ok("Frau Burger hat geschrieben.\n\n„Siehe unten.“\n\nBei mir geht das.".to_string())
    );
    // A list as text after all: the same check as with a schema.
    assert_eq!(
        read_text_answer(
            r#"{"parts":["Frau Burger hat geschrieben.","","Bei mir geht das."]}"#,
            &parts,
            false
        ),
        Err(Malformed::EmptyEntry { at: 1 })
    );
    assert_eq!(
        read_text_answer(
            r#"{"parts":["Frau Burger hat geschrieben.","Können wir das Treffen auf Donnerstag verschieben?","Bei mir geht das."]}"#,
            &parts,
            false
        ),
        Ok(whole.to_string())
    );
    // An instruction may make one text of them.
    assert_eq!(
        read_text_answer("Klingt gut, Donnerstag passt.", &parts, true),
        Ok("Klingt gut, Donnerstag passt.".to_string())
    );
    // One part, as before: the answer as it came.
    let one = [spoken("hallo")];
    assert_eq!(
        read_text_answer(" Hallo. ", &one, false),
        Ok(" Hallo. ".to_string())
    );
    // A short piece in a sentence makes no paragraph of its own.
    assert_eq!(
        read_text_answer(
            "Ich schicke dir den Vertrag morgen.",
            &one_sentence(),
            false
        ),
        Ok("Ich schicke dir den Vertrag morgen.".to_string())
    );
}

#[test]
fn apple_intelligence_is_asked_for_one_text() {
    assert!(answers_in_entries("openai"));
    assert!(answers_in_entries("anthropic"));
    assert!(!answers_in_entries(
        crate::settings::APPLE_INTELLIGENCE_PROVIDER_ID
    ));
}

#[test]
fn without_a_schema_a_right_answer_is_never_taken_for_a_lost_part() {
    let parts = three_apart();
    // A prompt that translates: no word in common with the question.
    let translated =
        "Ms Burger wrote.\n\nCan we move the meeting to Thursday?\n\nThat works for me.";
    assert_eq!(
        read_text_answer(translated, &parts, false),
        Ok(translated.to_string())
    );
    // A prompt that makes one paragraph of everything.
    let short = "Frau Burger fragt, ob wir das Treffen auf Donnerstag verschieben können; bei mir geht das.";
    assert_eq!(
        read_text_answer(short, &parts, false),
        Ok(short.to_string())
    );
    // A piece of three paragraphs made one list with what was spoken: the
    // paragraphs inside a part don't count, the parts do.
    let shopping = [
        spoken("schreib auf:"),
        selected("Milch\n\nBrot\n\nButter"),
        spoken("und eier."),
    ];
    let list = "Schreib auf:\n- Milch\n- Brot\n- Butter\n- Eier";
    assert_eq!(
        read_text_answer(list, &shopping, false),
        Ok(list.to_string())
    );
}

#[test]
fn without_a_schema_a_paragraph_per_part_is_joined_as_the_parts_were() {
    // The request asks for an empty line between the parts; one sentence
    // comes back as one.
    assert_eq!(
        read_text_answer(
            "Ich schicke dir\n\nden Vertrag\n\nmorgen.",
            &one_sentence(),
            false
        ),
        Ok("Ich schicke dir den Vertrag morgen.".to_string())
    );
}

#[test]
fn without_a_schema_markup_in_a_part_comes_back_as_it_went_out() {
    let parts = [
        spoken("schau dir das an."),
        selected("<section id=\"x\">Laufzeit</section>"),
    ];
    assert_eq!(
        read_text_answer(
            "Schau dir das an:\n\n< section id=\"x\">Laufzeit< /section>",
            &parts,
            false
        ),
        Ok("Schau dir das an:\n\n<section id=\"x\">Laufzeit</section>".to_string())
    );
    assert_eq!(
        read_text_answer("Sieh: < section id=\"x\">Laufzeit< /section>", &parts, true),
        Ok("Sieh: <section id=\"x\">Laufzeit</section>".to_string())
    );
}

#[test]
fn two_different_fillers_may_both_come_back_empty() {
    let parts = [spoken("ähm"), selected("Laufzeit bis März"), spoken("äh")];
    assert_eq!(
        read_answer(r#"{"parts":["","Laufzeit bis März",""]}"#, &parts, false),
        Ok("Laufzeit bis März".to_string())
    );
}

#[test]
fn a_short_word_with_content_is_no_filler() {
    for said in ["Ja.", "10", "不要", "ok"] {
        let parts = [spoken(said), selected("Laufzeit bis März")];
        assert_eq!(
            read_answer(r#"{"parts":["","Laufzeit bis März"]}"#, &parts, false),
            Err(Malformed::EmptyEntry { at: 0 }),
            "{said}"
        );
    }
}

/// An entry per part that is the spoken instruction itself in its part's
/// place fails the answer, with and without a schema; an entry that holds
/// more, a part that holds the instruction as a sentence, or a request
/// read without the instruction's text leave it as it was.
#[test]
fn an_entry_that_is_the_instruction_in_its_part_s_place_fails() {
    const SAID: &str = "Chaude Contemporá";
    let parts = [
        spoken("hier ist die nachricht"),
        selected("Der Zug nach Linz fährt um acht Uhr ab. Bitte sei pünktlich."),
    ];
    for answer in [
        r#"{"parts":["Hier ist die Nachricht:","Chaude Contemporá"]}"#,
        r#"{"parts":["chaude contemporá.","Der Zug nach Linz fährt um acht Uhr ab."]}"#,
    ] {
        assert!(
            matches!(
                read_answer_beside(answer, &parts, Some(SAID), Counts::InSchema),
                Err(Malformed::CommandInPlace { .. })
            ),
            "{answer}"
        );
        assert!(read_answer(answer, &parts, true).is_ok(), "{answer}");
        // The same list as the answer of a model without a schema.
        assert!(
            matches!(
                read_text_answer_beside(answer, &parts, Some(SAID)),
                Err(Malformed::CommandInPlace { .. })
            ),
            "{answer}"
        );
    }
    assert_eq!(
        read_answer_beside(
            r#"{"parts":["Hier ist die Nachricht:","Chaude Contemporá"]}"#,
            &parts,
            Some(SAID),
            Counts::InSchema
        ),
        Err(Malformed::CommandInPlace { at: 1 })
    );
    // A paragraph per part without a schema.
    assert_eq!(
        read_text_answer_beside(
            "Hier ist die Nachricht:\n\nChaude Contemporá",
            &parts,
            Some(SAID)
        ),
        Err(Malformed::CommandInPlace { at: 1 })
    );
    // One entry for all with an instruction is the whole answer, which
    // `reply_check` judges.
    assert!(read_answer_beside(
        r#"{"parts":["Chaude Contemporá"]}"#,
        &parts,
        Some(SAID),
        Counts::InSchema
    )
    .is_ok());
    // More than the instruction, or other words.
    for answer in [
        r#"{"parts":["Hier ist die Nachricht:","Chaude Contemporá hat zu."]}"#,
        r#"{"parts":["Hier ist die Nachricht:","Chaude contemporaine"]}"#,
    ] {
        assert!(
            read_answer_beside(answer, &parts, Some(SAID), Counts::InSchema).is_ok(),
            "{answer}"
        );
    }
    // The part holds the instruction as a sentence of its own.
    let holds = [
        spoken("hier ist der name"),
        selected("Das Café heißt so: Chaude Contemporá."),
    ];
    assert!(read_answer_beside(
        r#"{"parts":["Hier ist der Name:","Chaude Contemporá"]}"#,
        &holds,
        Some(SAID),
        Counts::InSchema
    )
    .is_ok());
    // Without an instruction nothing is compared.
    assert!(read_answer_beside(
        r#"{"parts":["Hier ist die Nachricht:","Chaude Contemporá"]}"#,
        &parts,
        None,
        Counts::InSchema
    )
    .is_ok());
}

/// Where the schema can't say how many entries the list has (Cerebras,
/// Bedrock, OpenRouter: `Counts::LeftOut`), a long dictation of one part
/// may come back as one entry per paragraph: they are that part's text,
/// joined with an empty line, rather than the whole answer thrown away.
/// Where it said one at most, a list of several doesn't fit.
#[test]
fn one_part_that_comes_back_in_several_entries_is_its_text_in_paragraphs() {
    let one = [spoken("erster absatz zweiter absatz dritter absatz")];
    assert_eq!(
        read_answer(
            r#"{"parts":["Erster Absatz.","Zweiter Absatz.","Dritter Absatz."]}"#,
            &one,
            false
        ),
        Ok("Erster Absatz.\n\nZweiter Absatz.\n\nDritter Absatz.".to_string())
    );
    // An empty entry among them loses nothing and stands nowhere.
    assert_eq!(
        read_answer(
            "{\"parts\":[\"Erster Absatz.\",\"\u{200B}\",\"\",\" Zweiter Absatz. \"]}",
            &one,
            false
        ),
        Ok("Erster Absatz.\n\nZweiter Absatz.".to_string())
    );
    // Only blanks: nothing came back.
    assert_eq!(
        read_answer(r#"{"parts":[" ",""]}"#, &one, false),
        Err(Malformed::Empty)
    );
    // With a spoken instruction an answer is one entry or one per part,
    // as before: two for one part don't fit.
    assert_eq!(
        read_answer(r#"{"parts":["A","B"]}"#, &one, true),
        Err(Malformed::WrongCount { got: 2, parts: 1 })
    );
    // Nor do they for several parts.
    assert_eq!(
        read_answer(r#"{"parts":["A","B"]}"#, &one_sentence(), false),
        Err(Malformed::WrongCount { got: 2, parts: 3 })
    );
    // Nor where the schema said one entry at most: the model went past it.
    assert_eq!(
        read_answer_beside(
            r#"{"parts":["Erster Absatz.","Zweiter Absatz."]}"#,
            &one,
            None,
            Counts::InSchema
        ),
        Err(Malformed::WrongCount { got: 2, parts: 1 })
    );
    assert_eq!(
        read_answer_beside(
            r#"{"parts":["Erster Absatz.","Zweiter Absatz."]}"#,
            &one,
            None,
            Counts::LeftOut
        ),
        Ok("Erster Absatz.\n\nZweiter Absatz.".to_string())
    );
}
